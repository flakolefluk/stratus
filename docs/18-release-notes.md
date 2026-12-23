# Release notes

## v0.5.0 — 2026-12-23

**Stratus v0.5.0 — External managed providers and validation fixes** adds
first-class external database/cache provider presets across the API, CLI, MCP,
CRDs, Terraform provider, and dashboard, plus deploy warnings and correctness
fixes from Siren validation and post-release follow-ups. Published 2026-12-23
(annotated tag `v0.5.0` on `6204cbca`, Release workflow `51389866324`; GitHub
Release `Stratus 0.5.0` with 7 assets; bundle verified offline; GHCR digests
match; keyless release signatures and SBOM attestation verified; acceptance
host upgraded from v0.4.0 with data preserved in loop 898).

### Highlights

- **External DB/cache provider presets:** external database and cache creation
  accepts `provider` (`crates/domain/src/external.rs`), validates engine/URL
  compatibility, applies safe TLS defaults, persists `spec.externalProvider`
  on the CR, and is exposed in OpenAPI, CLI `--provider`, MCP schemas/
  descriptions/handlers, the operator CRD, Terraform `external_provider`
  resources/data sources, and dashboard attach forms/detail pages.
  - Database presets: `generic`, `aws-rds`, `aws-aurora`, `neon`,
    `planetscale`, `azure-flexible-server`, `gcp-cloud-sql`, `digitalocean`
    (Postgres defaults `sslmode=require`; MySQL defaults `ssl-mode=REQUIRED`).
  - Cache presets: `generic`, `aws-elasticache`, `upstash`, `azure-redis`,
    `gcp-memorystore`, `digitalocean` (`upstash` and `azure-redis` require
    `rediss://` TLS URLs).
  - Stratus attaches existing external endpoints; it does not provision these
    cloud services.
- **Prebuilt image deploy warnings:** `DeployAccepted` and awaiting-approval
  deploy responses include `warnings` when a prebuilt image has no applied or
  staged `deployCommand`; CLI `deploy`/`ship` print them. Platform-built images
  keep inheriting runtime deploy defaults; prebuilt images must set
  `deployCommand` explicitly. Regenerated the Rust API client for the field;
  OpenAPI, CLI help, and docs/12 explain setting it.
- **Gateway rate-limit clarity:** documented the global per-host + client-IP
  bucket (`gateway.rateLimit.rps`/`burst`, default 50/100) as an intentional
  hard ceiling; per-environment `rateLimitPerSecond`/`rateLimitBurst` only
  tighten it (effective limit = `min(global, env)`). Added the missing
  rate-limit fields to OpenAPI `UpdateEnvironment`, plus CLI/MCP/dashboard/
  chart/docs guidance. No precedence or behavior change.
- **Environment/preview certificate cleanup fix:** deleting an environment now
  removes each host's cert-manager `Certificate` first and then its target TLS
  `Secret` (`EnvironmentTarget::delete` captures CR hosts before deletion);
  direct environment deletion also cleans Domain-row hosts; preview deletion
  cleans the preview host and Preview CR hosts; application cascade cleans
  domains and CR/preview hosts too.
- **Build-cache PVC lifecycle fix:** the build-cache PVC uses Helm hook
  `pre-install,pre-upgrade` with `helm.sh/resource-policy: keep`, preserving
  existing claims while recreating a missing PVC on upgrade.
- **Images digest retry:** `scripts/resolve-image-digest.sh` retries and
  validates the pushed multi-arch digest before signing to handle the GHCR
  read-after-write race; all merge/sign steps in `images.yml` use it.
- **External SQS queue worker docs:** documented attaching workers to an
  existing SQS queue (README, docs/12/16/17/30, CLI README, OpenAPI
  `createQueue`), including `<queue>-sqs` credentials and operator-injected
  `SQS_QUEUE_URL`, `SQS_REGION`, `QUEUE_BACKEND=sqs`, `AWS_ACCESS_KEY_ID`,
  `AWS_SECRET_ACCESS_KEY`, and depth/autoscale via SQS
  `GetQueueAttributes`.

### Upgrade from v0.4.0

v0.5.0 adds no new control-plane database migrations. It adds one optional
CRD field (`spec.externalProvider` on Database/Cache CRs) and changes the
build-cache PVC Helm hook; follow `docs/28-upgrade-guide.md`:

```sh
./scripts/backup-control-plane.sh backup
kubectl apply --server-side --force-conflicts -f deploy/helm/stratus/crds/stratus.yaml
helm upgrade stratus oci://ghcr.io/flakolefluk/stratus/charts/stratus \
  --version 0.5.0 -n stratus-system -f my-values.yaml --atomic --timeout 10m
```

Pin the v0.5.0 chart/images by digest from `release-manifest.json` and verify
signatures with `scripts/cosign-release.sh verify`/`verify-sbom` (release
workflow identity `release.yml@refs/tags/v0.5.0`). Existing
`APP_KEY`/`STRATUS_SECRET_KEY`, webhook secrets, organizations, applications,
deployments, and Siren production data are preserved by the chart lookup.
Re-applying CRDs is required before the operator accepts `externalProvider`;
existing CRs remain valid. Existing build-cache PVC claims are kept across the
upgrade.

### Compatibility and known limitations

- **Runtimes:** Laravel Rust, Laravel PHP (FPM/Octane, PHP 8.5/8.6), and
  Laravel Go (Go 1.27+, `go.laravel.com v0.5.0`, Node 24 minimum/26 default)
  remain supported. Laravel Go is beta; pin to the tested framework version.
- **External providers:** presets validate engine/URL and apply TLS defaults
  only; Stratus does not provision cloud databases/caches. A dedicated MySQL
  operator is not built; attach a managed MySQL via external provider presets.
- **HA / multi-node:** unchanged from v0.4.0. Bundled Valkey is a single
  replica; shared Reverb presence across replicas remains upstream-blocked.
- **Custom domains:** public ACME HTTP-01 works on wildcard `sslip.io` hosts;
  DNS-01 against a real provider needs domain + DNS credentials.
- **Supply chain exceptions:** 24 documented vulnerability exceptions remain
  until 2027-03-18 (22 npm-bundled `tar@7.5.22` advisories and trixie-unfixed
  `libxml2`/`linux-libc-dev`); see `docs/38`.
- **Terraform provider:** resources/data sources include `external_provider`;
  the provider release workflow and registry listing have not been run yet.

---

## v0.4.0 — 2026-12-22

**Stratus v0.4.0 — Third runtime** adds the Laravel Go runtime
(`go.laravel.com`, Go 1.27+) with the same Stratus contract as Laravel
Rust/PHP. Published 2026-12-22 (annotated tag `v0.4.0` on `d1753a01`,
Release workflow `51160932887`; GitHub Release with 7 assets; bundle verified
offline; GHCR digests match; acceptance host upgraded from v0.3.0 with data
preserved).

### Highlights

- **Laravel Go runtime:** runtime spec, detection (`go.mod` + `go.laravel.com`
  or legacy `github.com/laravel/go-framework`), create/update/import/export
  validation, build-plan/doctor dispatch, OpenAPI/CLI/MCP/dashboard surfaces,
  and per-runtime doctor rules/runtime summary (`go_version`).
- **Go 1.27 + Node 26 base image:** `deploy/images/go` (`go:1.27-trixie`),
  local build script, Images `go-base`/`go:1.27` multi-arch builds, SBOM,
  keyless signing, Trivy gate, and release-manifest `go` base-image pin.
- **Generated Go build:** multi-stage Dockerfile with `npm ci`/`npm run build`
  gated on `package.json`/lockfile, non-secret temporary Vite build `.env`,
  optional `npm_token` BuildKit secret, Go/npm cache mounts, and
  `CGO_ENABLED=0 go build -o app .`; runtime copies only the binary, `public/`,
  and `storage/`.
- **Deploy lifecycle:** `/usr/local/bin/app migrate --force`, `/up` health,
  runtime env defaults (`APP_BASE_PATH=/workspace`, `SERVER_HOST=0.0.0.0`,
  `SERVER_PORT=8080`, safe empty `DB_CONNECTION`), generated `APP_KEY` plus
  missing-`APP_KEY` 422 preflight, managed/external/preview database/cache
  aliases, and zero-downtime deploy/rollback.
- **Fixtures and acceptance:** committed `laravel-go-app` fixture (Phases 4–6)
  and pinned `stock-go` starter fixture (`laravel/go` `c849ba1`,
  `go.laravel.com v0.5.0`, Inertia React + Vite Plus frontend). Full kind
  acceptance (loop 883) and fresh-host acceptance on main images (loop 885)
  covered build, frontend assets, `/up`, migrations, queue processing +
  failed-job retry, scheduler capture/CronJob, preview branch DB copy/refresh/
  drop, zero-downtime redeploy/rollback, scale-to-zero wake (11.79s on the
  fresh host), managed Reverb attach, and doctor 0 blockers.
- **Queues/workers:** default `/usr/local/bin/app queue:work --queue=<name>`,
  worker sizing/90s grace, `queue:restart` on deploy/rollback, failed-jobs
  list/retry/retry-all through the app binary, and Redis companion-key purge.
- **Scheduler/wake capture:** default `/usr/local/bin/app schedule:run`;
  deploy-time `schedule:list --json` parsing into `scheduleWakeTimes` with the
  PHP text fallback; sleeping-env wake at captured UTC cron.
- **Previews and Reverb:** runtime-aware preview branch DB aliases keep Go
  `DB_CONNECTION` empty while updating `DATABASE_URL`/`DB_*`; managed Reverb
  runs `/usr/local/bin/app reverb:start` and injects the 17
  `REVERB_*`/`PUSHER_*`/`VITE_REVERB_*` aliases; gateway WebSocket
  subscribe/ping-pong/publish fan-out verified on kind.
- **Fresh-host finding fixed:** staging removal of `DB_CONNECTION` (or other
  runtime defaults) could let the managed DB resource secret inject
  `DB_CONNECTION=pgsql` into a Go deploy. Deploy commands and rollouts now
  restore missing runtime defaults after staged env patches while explicit
  values win (loop 886, unit tests + live kind proof).
- **Supply-chain hardening:** CI remediation updated clippy/format checks,
  workflow vulnerability/action-pin tests for the Go base image, and bumped
  the Go fixtures to `golang.org/x/net v0.64.0` / `x/crypto v0.60.0` to clear
  CVE-2026-97044.

### Upgrade from v0.3.0

v0.4.0 adds no new control-plane database migrations and no CRD schema
changes. Back up the control-plane Postgres and sealing key, then follow
`docs/28-upgrade-guide.md`:

```sh
./scripts/backup-control-plane.sh backup
kubectl apply --server-side --force-conflicts -f deploy/helm/stratus/crds/stratus.yaml
helm upgrade stratus oci://ghcr.io/flakolefluk/stratus/charts/stratus \
  --version 0.4.0 -n stratus-system -f my-values.yaml --atomic --timeout 10m
```

Pin the v0.4.0 chart/images by digest from `release-manifest.json` and verify
signatures with `scripts/cosign-release.sh verify`/`verify-sbom` (release
workflow identity `release.yml@refs/tags/v0.4.0`). Existing `APP_KEY`/
`STRATUS_SECRET_KEY`, webhook secrets, organizations, applications, and
deployments are preserved by the chart lookup. Existing Laravel Rust and
Laravel PHP applications keep their runtime behavior.

### Compatibility and known limitations

- **Runtimes:** Laravel Rust, Laravel PHP (FPM/Octane, PHP 8.5/8.6), and
  Laravel Go (Go 1.27+, `go.laravel.com v0.5.0`, Node 24 minimum/26 default)
  are supported in v0.4.0. Laravel Go is beta; pin to the tested framework
  version and avoid untested future tags.
- **Go specifics:** builds use `CGO_ENABLED=0` and pure-Go drivers by default;
  `storage/` is ephemeral per replica (use S3-compatible storage for uploads);
  built-in Reverb is single-process and shared Reverb presence across replicas
  remains upstream-blocked. `DB_CONNECTION` should stay empty for Go (Stratus
  restores that default after staged env removals).
- **HA / multi-node:** unchanged from v0.3.0 (3-node k3s, bundled CNPG
  `postgres.instances=3`, operator leader election, PDBs/topology spread).
  Bundled Valkey is a single replica.
- **Custom domains:** public ACME HTTP-01 works on wildcard `sslip.io` hosts;
  DNS-01 against a real provider needs domain + DNS credentials.
- **Supply chain exceptions:** 24 documented vulnerability exceptions remain
  until 2027-03-18 (22 npm-bundled `tar@7.5.22` advisories and trixie-unfixed
  `libxml2`/`linux-libc-dev`); see `docs/38`.
- **Terraform provider:** resources and release workflow are shipped; the
  provider release workflow and registry listing have not been run yet.
- **Hardware note:** 8 GB RAM is recommended for cold Laravel Rust/Go builds;
  warm builds reuse the BuildKit cache.

---

## v0.3.0 — 2026-12-22

**Stratus v0.3.0 — Second runtime** adds the Laravel PHP runtime, usage cost
pricing, and scaled audit/usage exports with retention tiers. It builds on the
published v0.2.0 line and verifies the **v0.2.0 → v0.3.0 upgrade path**
(published 2026-12-22, tag `v0.3.0` on `43803db8`, Release workflow
`51100214893`).

### Highlights

- **Laravel PHP runtime (FPM + Octane):** runtime spec and PHP 8.5/8.6 base
  images (`php:{8.5,8.6}-{fpm,octane}-trixie`), Composer/npm-aware build
  plans with temporary build-time `.env` and BuildKit secrets, `php-entrypoint`
  env/worker sizing/graceful drain, `php artisan migrate --force`/`/up`
  probes, scheduler `schedule:run`/`schedule:list` wake capture, queue workers
  and Horizon, managed Reverb injection (`php artisan reverb:start`), per-runtime
  doctor rules, previews with branch databases, rollback, and scale-to-zero
  wake. Fresh-host PHP/Laravel acceptance on published v0.2.0 passed (loop
  868); its findings were fixed in loop 869 (build `.env` quoting, failed-jobs
  exec container + `pods/exec` RBAC, `helm --wait` build-cache hook PVC).
- **Upgrade and host validation:** the acceptance host was upgraded in place
  from published v0.2.0 to v0.3.0 with data, deployments, images, and webhook
  secrets preserved; the retention-tier migration applied on rollout.
- **Cost model:** opt-in micro-USD pricing for compute, scheduler, queue,
  database, cache, and API requests (`STRATUS_*_COST_MICROS_*`). Usage totals,
  per-application and per-environment reports, dashboard, CLI, CSVs, OpenAPI,
  and the Rust client expose `price_micros`/`cost_micros`; invoices remain
  optional/out of scope.
- **Scaled exports and retention tiers:** organization exports now upload both
  usage and audit CSVs (`exports/organizations/<slug>/{usage,audit}/<date>.csv`)
  with batched audit reads (no 100k cap) and S3 multipart uploads above 8 MiB.
  Organizations can select `standard` (30d), `extended` (90d), or `compliance`
  (365d) retention, or set `audit_retention_days`/`usage_retention_days`,
  capped by `STRATUS_AUDIT_RETENTION_MAX_DAYS`/`STRATUS_USAGE_RETENTION_MAX_DAYS`
  (365); scheduled pruning is tier-aware and retention preview reports usage
  counts and effective windows.

### Upgrade from v0.2.0

v0.3.0 adds one forward-only migration,
`2027_03_21_000000_add_retention_tier_to_organizations_table` (nullable
`retention_tier` and `usage_retention_days` columns on organizations). Back up
the control-plane Postgres and sealing key, then follow
`docs/28-upgrade-guide.md`:

```sh
./scripts/backup-control-plane.sh backup
kubectl apply --server-side --force-conflicts -f deploy/helm/stratus/crds/stratus.yaml
helm upgrade stratus oci://ghcr.io/flakolefluk/stratus/charts/stratus \
  --version 0.3.0 -n stratus-system -f my-values.yaml --atomic --timeout 10m
```

Pin the v0.3.0 chart/images by digest from `release-manifest.json` and verify
signatures with `scripts/cosign-release.sh verify`/`verify-sbom` (release
workflow identity `release.yml@refs/tags/v0.3.0`). Existing `APP_KEY`/
`STRATUS_SECRET_KEY` and webhook secrets are preserved by the chart lookup.
Default audit/usage retention remains 90 days unless an organization opts into
a tier or override; new pricing env vars default to 0 (unpriced).

### Compatibility and known limitations

- **Runtimes:** Laravel Rust and Laravel PHP (FPM/Octane, PHP 8.5/8.6) are
  supported in v0.3.0.
- **HA / multi-node:** multi-node/HA remains validated as in v0.2 (3-node k3s,
  bundled CNPG `postgres.instances=3`, operator leader election, PDBs/topology
  spread). Bundled Valkey is a single replica and shared Reverb presence
  across replicas stays pinned to one pod until upstream Redis-backed presence
  lands; use external managed Redis/Valkey for cache HA and external managed
  MySQL for MySQL HA.
- **Custom domains:** public ACME HTTP-01 works on wildcard `sslip.io` hosts;
  DNS-01 against a real provider needs domain + DNS credentials.
- **Supply chain exceptions:** 24 documented vulnerability exceptions remain
  until 2027-03-18 (22 npm-bundled `tar@7.5.22` advisories and trixie-unfixed
  `libxml2`/`linux-libc-dev`); see `docs/38`.
- **Terraform provider:** resources and release workflow are shipped; the
  provider release workflow and registry listing have not been run yet.
- **Hardware note:** 8 GB RAM is recommended for cold Laravel Rust builds;
  warm builds reuse the BuildKit cache.

---

## v0.2.0 — 2026-12-22

**Stratus v0.2.0 — Real environment** is the second tagged release
(published 2026-12-22, tag `v0.2.0` on `9157f9d2`). It consolidates the v0.2
scope (workers/queues, scheduler, managed
Postgres/Valkey, env/secrets, S3, health/rollback, deploy hooks/webhooks,
native previews, backups/restore, signed multi-arch images/chart, bundled
Zot/BuildKit) into the release line and verifies the published
**v0.1.0 → v0.2.0 upgrade path**.

### Highlights

- **Release and upgrade engineering:** published `v0.1.0` OCI chart + release
  images resolve by digest and verify keyless; the upgrade rehearsal backs up
  and restores the control-plane database, checks sealed keys/org secrets/data
  survive, verifies the no-op migration path, rolls back, and simulates a
  pending migration (forward-only rollback) on kind. `scripts/rehearse-upgrade.sh`
  defaults to the published v0.1.0 source; offline coverage added.
  `scripts/rehearse-upgrade-host.sh` (`make upgrade-rehearsal-host`) runs the
  same phases on a fresh real Linux host with bundled CNPG/Valkey, and passed
  live on a temporary Hetzner host (published v0.1.0 → repository 0.2.0 chart
  + main images; backup/restore, no-op + pending migration, rollbacks).
- **High availability / multi-node:** operator Lease-based leader election
  (`coordination.k8s.io/v1`, graceful controller shutdown, chart RBAC/env,
  `operator.leaderElection`), CNPG `postgres.instances` (3-instance bundled
  Postgres HA), and database-cache single-runner locks for all 43 control-plane
  scheduled tasks. Validated on a 3-node k3s embedded-etcd cluster with CNPG
  3/3 spread across nodes, operator leader failover, Postgres primary failover,
  node loss + recovery, PDBs and topology spread; scale
  `cnpg-controller-manager` to 2 replicas for Postgres operator HA. Bundled
  Valkey remains a single replica and Reverb presence stays pinned to one pod.
- **Preview and Git flow refinements:** native PR preview builds, deploy-on-push
  for matching environment branches (live-verified), automatic GitHub webhook
  registration (`stratus previews-setup`), PR preview comments with
  URL/status/commit updates, fork-PR safety gate, preview database branches,
  TTL cleanup.
- **Build performance and disk safety:** Laravel Rust Cargo `build-dir`
  (`/usr/local/cargo/build`) is cached, buildkitd GC is capped, and old layer
  snapshots are pruned after each cached build (`buildctl prune --keep-storage`)
  with configurable `build.cache.maxMb` (default 5000 MB) and a six-hourly
  safety prune. Warm preview builds are ~2 minutes on the acceptance host
  (cold ~15 minutes).
- **Real-host acceptance (Hetzner CX23, 2 vCPU / 4 GB, k3s):** one-command
  install, public Let's Encrypt TLS, Siren production with managed
  Postgres/Valkey/queue/Reverb, backups/restore, agent approvals and signed
  webhooks/page, remote MCP profiles, live build logs, doctor 0 blockers /
  0 warnings.

### Upgrade from v0.1.0

No new database migrations are required for v0.2.0. Follow
`docs/28-upgrade-guide.md`:

```sh
./scripts/backup-control-plane.sh backup
kubectl apply --server-side --force-conflicts -f deploy/helm/stratus/crds/stratus.yaml
helm upgrade stratus oci://ghcr.io/flakolefluk/stratus/charts/stratus \
  --version 0.2.0 -n stratus-system -f my-values.yaml --atomic --timeout 10m
```

Pin the v0.2.0 chart/images by digest from `release-manifest.json` and verify
signatures with `scripts/cosign-release.sh verify`/`verify-sbom` (release
workflow identity `release.yml@refs/tags/v0.2.0`). The chart preserves
`APP_KEY`/`STRATUS_SECRET_KEY` across upgrades; keep `controlPlane.replicas=1`
until the migrate init container finishes, then scale out for HA.

### Compatibility and known limitations

- **Runtime:** Laravel Rust only; Laravel PHP (FPM/Octane, PHP 8.5/8.6) remains
  a v0.3 preview.
- **HA / multi-node:** multi-node/HA is validated with 3-node k3s embedded
  etcd, bundled CNPG `postgres.instances=3`, replicas for control-plane/
  gateway/operator/mcp, PDBs/topology spread, and operator leader election
  (see `docs/07` loop 866). Bundled Valkey is a single replica and shared
  Reverb presence across replicas stays pinned to one pod until upstream
  Redis-backed presence lands; use external managed Redis/Valkey for cache HA
  and external managed MySQL for MySQL HA. Scale `cnpg-controller-manager` to
  2 replicas when running Postgres HA.
- **Custom domains:** public ACME HTTP-01 works on wildcard `sslip.io` hosts;
  DNS-01 against a real provider needs domain + DNS credentials.
- **Supply chain exceptions:** 24 documented vulnerability exceptions remain
  until 2027-03-18 (22 npm-bundled `tar@7.5.22` advisories and trixie-unfixed
  `libxml2`/`linux-libc-dev`); see `docs/38`.
- **Terraform provider:** resources and release workflow are shipped; the
  provider release workflow and registry listing have not been run yet.
- **Hardware note:** 8 GB RAM is recommended for cold Laravel Rust builds;
  warm builds reuse the BuildKit cache.

---

## v0.1.0 — 2026-12-22

**Stratus v0.1.0** is the first tagged release: a self-hosted, open-source
Laravel Cloud on Kubernetes that you own. v0.1 supports **Laravel Rust
applications only**.

### Highlights

- **Environments and deployments:** zero-downtime rollouts, health checks,
  rollback, retry, cancel, restart, staged config, sealed snapshots, doctor
  rules, scale-to-zero, scheduler, queue workers, autoscaling, canaries, and
  deployment history with live build logs.
- **Managed resources:** Postgres (bundled CNPG or external), MySQL (bundled
  or external), Valkey, queues, S3-compatible buckets, Reverb WebSockets, read
  replicas, PITR, backups, restores, verification, schedules, metrics sidecars,
  and resource attachments to environments/previews.
- **Previews and Git flow:** native GitHub PR preview builds from webhooks,
  deploy-on-push for matching environment branches, automatic GitHub webhook
  registration (`stratus previews-setup`), PR preview comments with
  URL/status/commit updates, fork-PR safety gate, preview database branches,
  TTL cleanup, and dashboard preview links/logs.
- **Builds:** isolated in-cluster BuildKit Jobs with a shared cache PVC,
  Cargo `build-dir` cache reuse (warm preview builds ~2 minutes on the
  acceptance host), registry push, configurable cache limit/GC, and digest
  pinning support via release manifests.
- **Edge and TLS:** host routing, gateway TLS, internal CA, Let's Encrypt
  HTTP-01 ACME, cert-manager bridge, custom domains, `forceHttps`, security
  headers, rate limits, CIDR allowlists, response cache, wake proxy, and
  route telemetry.
- **Agent-first operations:** scoped API tokens with budgets, client/IP pins,
  human-only approvals with signed links, single-use retry, audit, usage
  attribution, retrying signed webhooks, remote MCP (`read`/`deploy`/`admin`
  profiles), CLI, OpenAPI, and Terraform provider.
- **Dashboard:** dark operator theme with form-first workflows for
  applications, environments, resources, deployments, previews, approvals,
  tokens, usage, audit, and platform maintenance.
- **Supply chain and install:** multi-arch GHCR runtime images and base images,
  keyless cosign signatures, CycloneDX SBOM attestations, Trivy vulnerability
  gate, signed OCI Helm chart, one-command k3s installer, release manifest,
  checksums, release bundle, and offline release verifier.

### Verified on a real host

The v0.1.0 acceptance run on a Hetzner CX23 VPS (2 vCPU / 4 GB, Ubuntu 24.04,
k3s) verified the one-command install (82s), public Let's Encrypt TLS, Siren
production deployment with managed Postgres/Valkey/queue/Reverb, backup and
restore, agent deployment/action approvals, signed approval webhooks/page,
remote MCP profiles, native PR previews and PR comments, deploy-on-push,
BuildKit cache reuse, and `doctor` with 0 blockers / 0 warnings. Full records
are in `docs/07` and `docs/23`.

### Compatibility and known limitations

- **Runtime:** Laravel Rust only in v0.1; Laravel PHP (FPM/Octane, PHP 8.5/8.6)
  is a v0.3 preview and is not part of the v0.1 support contract.
- **Multi-node/HA:** single-node validation is complete; multi-node and
  Postgres HA operator validation require additional hardware. Shared Reverb
  presence across replicas is pinned to one pod until upstream Redis-backed
  presence lands. Use external managed MySQL for MySQL HA.
- **Custom domains:** public ACME HTTP-01 works on wildcard `sslip.io` hosts;
  DNS-01 against a real provider needs your domain + DNS credentials.
- **Supply chain exceptions:** 24 documented vulnerability exceptions remain
  until 2027-03-18 (22 npm-bundled `tar@7.5.22` advisories and trixie-unfixed
  `libxml2`/`linux-libc-dev`); see `docs/38`.
- **Terraform provider:** resources and release workflow are shipped; the
  provider release workflow and registry listing have not been run yet.
- **Hardware note:** 8 GB RAM is recommended for cold Laravel Rust builds;
  warm builds reuse the BuildKit cache.

### Install

See `docs/12-first-install.md` for prerequisites and install, and
`docs/38-releasing-and-publishing.md` for verifying the release bundle,
signatures, and SBOM attestations.

```sh
helm upgrade --install stratus \
  oci://ghcr.io/flakolefluk/stratus/charts/stratus \
  --version 0.1.0 --namespace stratus-system --create-namespace \
  --set domain=apps.example.com \
  --set ingress.host=console.apps.example.com \
  --set secrets.dashboardPassword='choose-a-long-password' \
  --set gateway.tls.acme.enabled=true \
  --set gateway.tls.acme.email=ops@example.com
```

---

> Earlier release-note passes: the Laravel PHP runtime preview (loops 780-815)
> and the agent-first fleet surface (loops 634-706). ADR-0010 is the agent
> decision record; ADR-0011 enables Laravel PHP development for v0.3. `docs/14`
> is the fleet runbook; `docs/16` is the generated interface reference;
> `docs/37` is the Laravel PHP runtime plan.

## Publishing and supply chain (loops 826-829; pre-release tags and release workflow 830-834)

See [`docs/38-releasing-and-publishing.md`](38-releasing-and-publishing.md) for
the complete publishing and release runbook.

- **Public GHCR publishing:** `.github/workflows/images.yml` builds multi-arch
  `ghcr.io/flakolefluk/stratus/{control-plane,operator,gateway,wake-proxy,mcp}`
  on `main` with the moving dev alias `main` and immutable full-commit
  `sha-<40 hex>` tags (mutable chart-version tags are reserved for future
  tagged releases; none exist yet), plus `rust:1.100-trixie` and
  `php:{8.5,8.6}-{fpm,octane}-trixie`, with SBOM and secret-scan artifacts;
  changed-image detection skips untouched images, per-image concurrency
  serializes publishing, and CI cancels superseded runs (loops 826, 830
  follow-up). Manual dispatch takes `images=<targets>` or `force_all=true`
  and otherwise diffs the HEAD commit like a push (loop 842).
- **Chart OCI publishing:** the `Images` workflow packages the Helm chart with
  its versioned docs site, SBOM, secret scan, manifest, checksums, and release
  bundle and pushes it to `ghcr.io/flakolefluk/stratus/charts` on chart or
  release-script changes (and `workflow_dispatch`) as a unique dev prerelease
  `<chart-version>-dev.g<full SHA>`; `0.1.0` is reserved for the first tagged
  release and `dist/chart-digest.txt` records the pushed manifest digest
  (loops 827, 830 follow-up).
- **Keyless cosign signing:** every pushed image and the chart are signed
  keyless in CI (GitHub Actions OIDC → Sigstore Fulcio/Rekor) by digest and
  verified against the exact workflow identity; `scripts/cosign-release.sh`
  verifies published artifacts for operators, while `make chart-sign` still
  supports local keys and `STRATUS_COSIGN_KEYLESS=1` (loop 827).
- **CycloneDX SBOM attestations:** every published image and the OCI chart
  also receive a keyless cosign SBOM attestation from the per-job
  `dist/sbom.cdx.json`, verified in CI and inspectable with
  `scripts/cosign-release.sh verify-sbom <ref>` (keyless or local key); local
  Zot proved attestation/verification and wrong-key/missing-attestation
  rejection (loop 829).
- **Tag-triggered release workflow:** `.github/workflows/release.yml` runs on
  `vX.Y.Z` tags, validates the tag against `Chart.yaml`, publishes immutable
  `X.Y.Z` + `sha-<full SHA>` runtime images and chart with keyless signatures
  and SBOM attestations under the tag workflow identity, verifies the pinned
  base images, and assembles a digest-pinned release manifest, checksums,
  bundle, and GitHub Release (loop 833; offline-tested, no release cut yet).
- **Local release dry run:** `make release-dry-run` validates a tag, publishes
  the chart and stub runtime/base manifests to a throwaway local Zot
  repository, signs/attests them with a throwaway local cosign key, runs
  `assemble-release.sh`, validates the manifest/checksums/bundle, and cleans
  up — exercising the full release path without a git tag or GitHub release
  (loop 834).
- **Base-image digest pinning:** set `STRATUS_BASE_IMAGE_MANIFEST` to a
  `release-manifest.json` and build plans pin `FROM` to
  `release.base_images` digests for Rust and PHP 8.5/8.6 FPM/Octane (fail
  closed on malformed manifests); runtime specs declare their manifest keys,
  explicit `STRATUS_BUILD_BASE_IMAGE[_PHP]` registry overrides still win, and
  the build-plan API exposes the effective `base_image` (loop 843).

## Laravel PHP runtime (v0.3 preview, loops 780-815)

Stratus can build and deploy stock Laravel PHP applications on the same
control plane, operator, gateway, CLI, MCP, and dashboard as Laravel Rust.
v0.1 remains Laravel Rust only; PHP is developed as the v0.3 second runtime.

### Highlights

- **Runtime abstraction:** `php-laravel` runtime spec, detection from
  `composer.json`, create/update/import/export validation, build-plan
  selection, per-runtime doctor dispatch, and runtime surfaces in the API,
  CLI, MCP, OpenAPI, and dashboard (loop 780).
- **PHP base images:** PHP 8.5/8.6 FPM + Nginx + Composer + Node matrix,
  `-octane-bookworm` FrankenPHP variant, local Zot/kind build script,
  `STRATUS_BUILD_BASE_IMAGE_PHP`, workflow SBOM/scan, and snapshot checks
  (loops 782/788). **PHP 8.6 is the default** (loop 808), with 8.5 still
  supported; the 8.6 images build `phpredis` 6.4.0RC3 from source and add
  `mbstring` fallback when PECL is absent.
- **Build plan and Dockerfile:** Composer install, cache mounts, temporary
  non-secret build `.env`, runtime config cache after env rendering, and
  BuildKit secrets `composer_auth`/`npm_token` (private Composer and npm auth
  proven live with 401 without auth and no token in logs, image layers, or
  config; loops 783/798/799). Node steps are gated on `package.json`, run
  `npm ci` only with `package-lock.json`, and `npm run build` only when
  `scripts.build` exists (loops 812/813). Monorepo `root_directory` is
  normalized into the Dockerfile `COPY` and GitHub detection (loop 796), and
  negative manifests cover unsupported/incomplete apps (loop 797).
- **Runtime container:** `php-entrypoint` renders runtime-only
  `/workspace/.env` (0600, uid 1000), prepares storage/bootstrap dirs, runs
  `php artisan optimize` for `STRATUS_CONFIG_CACHE=runtime`, derives
  PHP-FPM workers from container memory, supervises Nginx + PHP-FPM with log
  forwarding and graceful `SIGTERM` drain, and sets `STOPSIGNAL SIGTERM`
  (loop 784). `PHP_RUNTIME=octane` starts FrankenPHP with memory-derived
  workers and `OCTANE_WORKERS`/`LARAVEL_CLOUD_OCTANE_WORKERS` override
  (loop 788).
- **Deploy lifecycle:** default `php artisan migrate --force`, `/up` probes,
  `DB_*`/`REDIS_*`/`REVERB_*`/`PUSHER_*` aliases from resources and previews,
  zero-downtime redeploy/rollback, and scale-to-zero wake (loops 785/786).
  Deploy-time `php artisan schedule:list` capture wakes sleeping environments
  at due cron times, with captured wake times/count and next wake timestamp
  on the status API, dashboard, and CLI (loops 791-793). Managed Reverb runs
  `php artisan reverb:start` with gateway WebSocket routing and multi-replica
  publish fan-out (loops 794/795). Previews copy/refresh/drop branch databases
  and inherit base environment secrets (loops 790/802).
- **Fixtures and acceptance:** committed `stock-laravel` (Laravel 13.48,
  Composer/npm locks, migrations, `/fixture`, queue job, scheduler), Octane,
  preview, Horizon, managed-cache queue depth/purge/autoscale, and PHP 8.6
  FPM/Octane deployments were proven live on kind; the dev gateway image was
  rebuilt with the `waking` fix and 5s scale-to-zero wake was verified on
  both FPM and Octane (loops 800-810); PHP 8.5 was re-verified on the stock
  fixture after the 8.6 default promotion for both FPM (loop 817) and
  Octane (loop 819), completing the 8.5/8.6 × FPM/Octane matrix.
- **Doctor and preflight:** PHP doctor rules (Octane/worker validation,
  prebuilt deploy command, lockfiles, PHP constraints, base extensions,
  Octane/Reverb packages, queue/schedule guidance) and effective runtime
  summary (loop 789); prebuilt warning resolved from deployment image
  provenance so git-built environments do not warn (loop 811).
  `php-laravel` deploys missing `APP_KEY` return a **422** before enqueueing
  (loop 814), honoring organization and attached-resource `envFrom` secrets
  plus pending staged env changes (loop 815).

### Verification

Full live records are in `docs/07-m1-cluster-validation.md`. The pass ended
with throwaway resources cleaned up: 6 default pods, 0 Jobs, apps `[siren]`,
staging HTTP/HTTPS 200, and disk ~2.8 GiB free on `/`. Tests at loop 815:
control plane **371**, domain **64**, CLI 6, MCP 291 tools / 14 static + 14
templated resources / 11 prompts, Rust client 243 models / 362 methods, 363
REST operations, 307 CLI commands; `scripts/test-php-image.py` passes.

### Compatibility notes

- PHP 8.6 is the default; `PHP_VERSION=8.5` remains supported. Unsupported
  PHP versions, `PHP_RUNTIME` values, and Octane worker counts return **422**
  on build-plan/deploy.
- `APP_KEY` must be present in applied env, the environment Secret,
  organization secrets, attached-resource `<resource>-env` secrets, or
  pending staged env edits; otherwise doctor blocks and deploys return **422**.
- Node build steps are skipped for Composer-only apps, lockfile-less apps skip
  `npm ci`, and apps without `scripts.build` skip `npm run build`.
- Build-time secrets come only from BuildKit secrets and are redacted from
  logs; runtime `.env` is rendered at container start, never baked into
  images.
- File uploads still need S3-compatible storage; SQLite in production and
  file cache/session with multiple replicas remain doctor blockers.

## Agent-first fleet pass (loops 634-706)

ADR-0010 is the decision record; `docs/14` is the operator runbook; `docs/16`
is the generated interface reference.

### Highlights

Stratus is now usable by external agents as first-class principals. A coding
agent can discover the API, deploy an app, hit a confirmation or approval gate,
wait for a human, and retry the exact approved call — while the operator sees
who did what, from which client and address, at what cost.

#### Identity and access

- Token actors (`human`/`agent`), capability scopes (`read`/`deploy`/`manage`/
  `admin`; `write` is legacy admin), organization/application/environment
  bindings.
- Lifetime request budgets per token and rolling 30-day budgets per
  organization, with warnings and reset semantics.
- Per-token minute limits, rotation overlap, client pins
  (`allowed_clients`), IP pins (`allowed_ips`), and updatable policy without
  rotating the secret.
- Agents cannot decide approvals; human tokens and signed links decide.

#### Approvals

- Deployment approvals bind image+commit; action approvals bind
  `method|path|body`.
- The destructive gate returns `428` for confirmation/dry-run and `202
  approval_required` for approval-required tokens; confirm never bypasses.
- Approve/reject/amend/ask, single-use consumption with audit, expiry,
  reminders for every approval, bulk decisions, per-row and bulk inbox actions,
  status/kind/application filters, and signed no-login `/a/{id}` links.
- CLI `--approval`, MCP `_approval`, and clear retry errors close the loop.
- Per-application approval webhook URL and sealed signing secret override the
  organization defaults (loop 736).

#### Usage, cost, and alerts

- Hourly API usage buckets per token/client/actor/environment with shares,
  optional pricing, and CSV.
- Cost model prices compute, scheduler, queue, database, cache, and API
  request usage in micro-USD (`STRATUS_*_COST_MICROS_*`); totals, per-application
  and per-environment reports, dashboard, CLI, and CSVs include costs.
- Audit and usage exports stream to customer buckets at scale (both usage and
  audit CSVs per organization, batched audit reads, S3 multipart uploads for
  large files). Retention tiers (`standard` 30d, `extended` 90d, `compliance`
  365d) plus per-organization audit/usage overrides drive tier-aware pruning.
- Reports, zero-filled daily series, spike detection, environment/actor/
  application/token/client filters, dashboard card and selects, CLI
  `usage-api*`/`fleet`, and MCP resources/prompts.
- Approval, reminder, budget, spike, and token-expiry webhooks retry through a
  delivery log with HMAC (per-organization secret or platform fallback).
- Cross-application delivery inspection (`/notifications`, CLI, MCP) and
  read-only review prompts.

#### Discovery and operations

- Remote MCP (Streamable HTTP) with `read`/`deploy`/`admin` profiles,
  `/llms.txt`, `stratus mcp-config`, resources (applications, environments,
  usage API/series/spikes, tokens, approvals, organizations, audit,
  notifications), and prompts (deploy, preview, usage review, approvals,
  token hygiene, fleet review, environment review, audit review, webhook
  failures).
- Audit rows store the reported client and can be filtered by it; audit
  subscriptions can filter by action, actor, and client.
- Retention jobs for usage, deliveries, and audit; generated interface,
  environment-variable, and changelog references.
- Versioned static docs site (`make docs-site`) with a per-release changelog
  and reproducible `stratus-docs-<version>.tar.gz` attached to chart and
  release packaging (loop 773).

### Verification

Every loop has a live record in `docs/07-m1-cluster-validation.md`. At loop
706: staging runs deployment 249, 6 pods, 0 Jobs, 0 approvals, no queued
deployments, doctor green, health/`/llms.txt`/MCP 200, 7 tokens none expiring.

Tests at that point: **309 control-plane + 31 operator (460)**, MCP 7, CLI 5,
generated client 5; 360 REST operations and 290 MCP tools.

### Compatibility notes

- Action digests now include the body; approvals created before loop 668 are
  invalid and must be re-requested.
- Unknown application/environment slugs on usage and approvals return empty
  results (usage 404s); they are no longer treated as "no filter".
- `X-Stratus-Confirm` no longer bypasses `require_approval`.
- `allowed_clients`/`allowed_ips` reject requests missing the corresponding
  header/address when set.
- Token budgets/rate windows and API usage buckets are now concurrency-safe
  (transaction-locked admission and upsert on a unique bucket index; migration
  `2027_03_19` dedupes existing buckets). Concurrent requests no longer lose
  budget increments or duplicate usage rows; response shapes are unchanged.
- The audit `client` column and usage `environment_id` were added; old rows
  have nulls.

### Not in this pass

- Published multi-arch images and a cold install on a real host.
- Zot/BuildKit in the install path, keyless cosign, multi-node HA, real DNS-01.
- Per-application webhook URLs for approvals (organization URL today).
