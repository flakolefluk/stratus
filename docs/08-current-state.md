# Current state and session handoff

> Snapshot: **2026-12-23** (loop 897 + compaction prep). Local kind + live Hetzner host validation environment.
> This file is the source of truth for resuming work after a context
> compaction or a machine restart.
>
> **v0.5.0 release prep (loop 898):** version bumped to `0.5.0` across Cargo
> manifests/lockfiles, Helm charts/values/installer, OpenAPI/client metadata,
> dashboard fallback, and release/upgrade scripts/tests; v0.5.0 release notes,
> upgrade notes, roadmap/gap inventory/support matrix/release docs/README/
> CHANGELOG refreshed. Owner approved the release; tag `v0.5.0`, Release
> workflow, and the acceptance-host upgrade follow in loop 898.
>
> **Compaction handoff:** no in-flight work; tree clean at `acc42544` plus this
> handoff commit. **`v0.4.0` is released** (annotated tag `v0.4.0` on
> `d1753a01`, Release workflow `51160932887` success, GitHub Release
> `Stratus 0.4.0` with 7 assets; bundle verified offline; GHCR digests match;
> keyless release signatures verified; `stratus-acceptance` on published chart
> `0.4.0` revision 18 with data preserved, backups
> `/root/stratus-backup-20261222T202414Z.sql` and
> `/root/stratus-values.yaml.bak-v040`). **Siren dogfood/production:**
> `siren:manual-27` at `https://production.apps.49-12-105-22.sslip.io` (`/up`
> 200, `/` 200, `/api/health` version `0.4.0`); Siren repo has loop harness at
> `../laravel-rust` (not modified by this repo).
> **Siren validation feedback closed (loop 897):** replied to Siren session
> `ses_d5f71911cffeM3FCFDcKQyEP1m`; Siren recorded the response as commit
> `ec904f6` in `../laravel-rust`. Outcomes: gateway global rate limit is an
> intentional hard ceiling (per-env only tightens); prebuilt image deploys
> require an explicit deploy command and now warn via API `warnings`/CLI/doctor;
> environment/preview deletion now removes cert-manager Certificates and TLS
> secrets; external SQS queue workers are documented across README/docs/16/17/
> 30/CLI/OpenAPI. `stratus-acceptance` remains on v0.4.0 until the next release
> / upgrade, so the old cert-leak behavior still applies there for now.
> **Completed in this pass:** loop 897 (Siren feedback), loop 896 (cache
> provider alias test fix), loop 895 (local dev binaries/CRDs refreshed to
> 0.4.0), loop 894 (Azure/GCP/DigitalOcean provider presets), loop 893
> (Terraform + dashboard provider presets), loop 892 (Images digest retry),
> loop 891 (external DB/cache provider presets), loop 890 (published v0.4.0
> fresh-host acceptance), loop 889 (build-cache PVC lifecycle fix). Details in
> `docs/07` and `docs/19`.
> **Verification:** domain tests **78**, control-plane tests **426**,
> operator/CLI/MCP `cargo check`, domain/control-plane/operator clippy,
> `cargo fmt --check`, `packages/terraform-provider` `go test ./...`/`go vet`/
> `gofmt -l`, dashboard `npm run types:check`/`npm run build`,
> `scripts/chart-check.sh`, `make docs-check`, YAML parse checks,
> `scripts/test-release-publishing.py`, `scripts/test-release-dry-run.py`,
> `scripts/check-action-pins.py`, and `git diff --check`. CI `51361365060`
> green on `acc42544`; Images `51359854926` green on `7cfe689e` (control-plane,
> gateway, mcp builds/publish/sign/attest/scan). Live local kind verified
> prebuilt deploy warning and env-delete Certificate/Secret cleanup; local dev
> control plane/operator binaries rebuilt from main and health `0.4.0`.
> **Environment:** temporary `stratus-v040-probe` server/firewall deleted; only
> `stratus-acceptance` server/firewall remain. Local disk ~3.5 GiB free; local
> kind 6 pods, 0 Jobs/CronJobs, apps `[siren]`, staging HTTP/HTTPS 200;
> port-forwards 55432/56379/18084/18443 running. **No unblocked Stratus repo
> work remains**; blocked items: public DNS-01 creds, real-cloud metadata
> denial, upstream Reverb Redis presence, Terraform provider release/listing,
> time-gated vulnerability exceptions, dedicated MySQL operator.

## Completed loops 889-897 (2026-12-22/23)

- **Loop 889 — build-cache PVC lifecycle:** `deploy/helm/stratus/templates/build-cache.yaml`
  uses `helm.sh/hook: pre-install,pre-upgrade` with `helm.sh/resource-policy:
  keep`; missing `stratus-build-cache` PVCs are recreated on `helm upgrade`
  while existing claims are preserved and `helm install --wait` still skips
  the `WaitForFirstConsumer` wait. Minimal Helm live test on kind passed;
  chart-check/docs updated.
- **Loop 890 — published v0.4.0 fresh-host acceptance:** temporary Hetzner
  cpx32 `stratus-v040-probe` (`5.75.231.159`), k3s v1.37.4+k3s1, Helm 3.22.2,
  cosign v2.4.3, CNPG v1.25.1, cert-manager v1.17.1. Verified published chart
  `sha256:87094137…` + five release image digests keyless with release-tag
  identity and base `go:1.27-trixie` digest `9671f664…`; installed chart
  pinned by digest (revision 1, 8 pods Running, build-cache PVC Pending as
  designed), Let's Encrypt console TLS, `/api/health` 401/200 version `0.4.0`.
  Stock Laravel Go (`stock-go`, managed Postgres/Valkey, queue, scheduler)
  built/deployed (5 migrations), served `/up` + `/` + `/fixture` with public
  TLS, processed queue + scheduler, redeployed `realhost-v2`, rolled back to
  release 1, created/deleted a branch-DB preview (`preview-v1`), and woke from
  scale-to-zero in 12s. Cleaned up app, resources, server, and firewall.
- **Loop 897 — Siren validation feedback:** rate-limit docs/UX clarified
  (global ceiling; env-only tightening), prebuilt deploy warnings added across
  API/CLI/OpenAPI/doctor/docs, environment/preview certificate cleanup fixed
  and live-verified, SQS queue worker docs added (README/docs/12/16/17/30/CLI/
  OpenAPI); regenerated Rust API client for `DeployAccepted.warnings`;
  control-plane tests **426 passed**.
- **Loop 896 — provider alias test fix:** updated control-plane cache handler test to use `oracle-cache` as unknown and cover Azure Cache for Redis/`memorystore` aliases; control-plane lib tests **425 passed**.
- **Loop 895 — local dev refresh:** rebuilt `/tmp/stratus-control-plane` and
  `/tmp/stratus-operator` from main with a throwaway target dir, restarted
  both host processes, applied current CRDs; local health `0.4.0`, apps
  `[siren]`, staging HTTP/HTTPS 200.
- **Loop 894 — additional external providers:** Azure Flexible Server, GCP
  Cloud SQL, DigitalOcean database presets and Azure Cache for Redis, GCP
  Memorystore, DigitalOcean cache presets across domain/OpenAPI/MCP/CLI/
  dashboard/Terraform docs; live local API verification passed.
- **Loop 893 — Terraform + dashboard provider presets:** Terraform
  `stratus_database`/`stratus_cache` resources accept `external_provider` and
  expose it on resources/data sources; dashboard external attach forms offer
  provider selects and detail/list pages display the provider; assets rebuilt.
- **Loop 892 — Images digest retry:** `scripts/resolve-image-digest.sh` retries
  and validates the pushed multi-arch digest before signing; all four Images
  merge steps use it; workflow tests updated. Dispatched `operator` publish
  run `51239649032` passed build/sign/attest/scan.
- **Loop 891 — provider-specific external DB/cache adapters:**
  `crates/domain/src/external.rs` adds provider normalization and TLS
  defaults; `CreateDatabase`/`CreateCache` accept `provider`; normalized URL
  is stored in `<name>-env` and `spec.externalProvider` on the CR; CRD,
  operator structs, OpenAPI, CLI `--provider`, and MCP schemas/handlers
  updated; docs/12/17/10/30/31 updated. Live verification on the temporary
  host against a scratch `stratus_adapter` database passed (Neon `sslmode=require`
  default, Upstash `rediss://` requirement, 422 plaintext rejections, CRD
  persistence); scratch app/DB cleaned up.

## Remaining blocked work

- Public ACME DNS-01 live proof (owner domain + DNS provider credentials).
- Real-cloud metadata denial (cloud node with egress enforcement).
- Shared Reverb presence across replicas (upstream Redis-backed presence).
- Terraform provider release/listing (owner tag/release approval + registry).
- Vulnerability exceptions (24, expire 2027-03-18; npm tar 8 / Debian fixes).
- A dedicated MySQL operator (not built; external managed MySQL is supported).


## v0.4.0 release and acceptance host upgrade (2026-12-22, loop 888)

- **Published:** annotated tag `v0.4.0` on `d1753a01`; Release workflow
  `51160932887` success; GitHub Release `Stratus 0.4.0` with 7 assets; bundle
  `/tmp/stratus-release-v0.4.0` verified offline (`verify-release.py
  --expect-version 0.4.0 --expect-tag v0.4.0 --expect-commit d1753a01…`;
  SBOM 845 components, secret scan clean 854 files); GHCR `0.4.0` chart/image
  digests match the manifest; keyless release signatures verified locally.
- **Host upgrade:** backed up DB `/root/stratus-backup-20261222T202414Z.sql`
  (1,802,675 bytes, sha256 `62e4e21f…`) and values
  `/root/stratus-values.yaml.bak-v040`; updated host repo to `v0.4.0`, applied
  CRDs, updated `/root/stratus-values.yaml` to v0.4.0 digests, upgraded
  published chart `0.4.0` (digest `87094137…`) to revision 18 (revision 17
  briefly used old v0.3.0 digests before the values edit was corrected);
  migrate init `No pending migrations found.`; all pods healthy; operator
  leader Lease moved to the new pod; webhook secret/sealing key unchanged;
  data and `siren:manual-25` preserved; console/Siren healthy; host root
  ~13 GiB free. Only `stratus-acceptance` server/firewall remain.


## v0.4.0 release preparation (2026-12-22, loop 887)

- **Version bump:** first-party Rust manifests/lockfiles, Helm charts and
  default image tags, `deploy/install/k3s.sh`, `scripts/chart-check.sh`,
  upgrade rehearsal scripts, release/installer/GHCR tests, OpenAPI, npm and
  Rust API client metadata, dashboard fallback version, and docs site
  examples now target `0.4.0`.
- **Docs:** added v0.4.0 release notes and upgrade notes (no new control-plane
  migrations or CRD changes from v0.3.0), refreshed first-install, environment
  variables (`GO_VERSION` + Go runtime defaults), testing, launch checklist,
  support matrix (Laravel Go supported in v0.4.0), roadmap, gap inventory,
  release/publishing status, Laravel Go plan status, README, and CHANGELOG;
  recorded loops 884-886 in `docs/07`/`docs/19`.
- **Verification:** `make docs-check`, `scripts/test-go-image.py`,
  `scripts/test-vuln-gate.py`, `scripts/test-release-publishing.py`,
  `scripts/test-release-dry-run.py`, `scripts/test-k3s-installer.sh`,
  `scripts/chart-check.sh`, `cargo fmt --check`, control-plane clippy/tests
  (423), and `git diff --check`. **Tag `v0.4.0`, Release workflow, bundle/GHCR
  verification, and acceptance host upgrade await explicit owner approval.**


## Laravel Go runtime Phase 10 stock starter + full kind acceptance (2026-12-22, loop 883)

- **Fixture:** `deploy/images/go/fixtures/stock-go` pins `github.com/laravel/go`
  starter `c849ba1` (Go 1.27, `go.laravel.com v0.5.0`, Inertia React + Vite Plus
  frontend with `package.json`/lock, `vite.config.ts`, `resources/views/app.html`,
  `Welcome.tsx`), keeps starter migrations/commands/tests, and adds fixture
  `GET /fixture` (reports `frontend_built`/`frontend_entry` from
  `public/build/manifest.json`, DB/migrations/events/failed jobs/queue/cache/
  session/schedule), `/fixture/record`, `/fixture/queue`, `/fixture/fail`,
  `fixture:heartbeat` every minute, `fixture_events` migration, and SQLite
  test-only `tests.New`. `scripts/test-go-image.py` snapshot checks and
  READMEs updated. No Rust/control-plane changes.
- **Local:** stock-go `go test ./...` 7 feature tests, `go vet`, `npm ci` +
  `npm run build` (`vp build` emitted `public/build/assets/app-*.js`); no
  committed `node_modules` or `public/build`.
- **Live kind proof:** throwaway `loop883-go` (git daemon `stock-go.git` commit
  `31d89ed`) + external Postgres `loop883_go`/`loop883-db` + env `loop883-prod`
  (`loop883.siren.local`, 256Mi, `FIXTURE_RELEASE=stock-v1`, database
  queue/cache/session, scheduler):
  - doctor **0 blockers** / 1 warning / 3 info; build-plan local Go base +
    `npm ci`/`npm run build`/`go build` Dockerfile; deployment 426 succeeded;
    `/up` 200 (HTTP + HTTPS), `/` Inertia HTML loads `/build/assets/app-*.js`
    (asset 200, 357 KB), `/fixture` `db_ok: true`, migrations 5,
    `frontend_built: true`, `frontend_entry: assets/app-DGchL9UB.js`,
    `stock-v1`, framework `0.5.0`, `go1.27.5`.
  - `scheduleWakeTimes: ["* * * * *","0 * * * *"]`, `schedulerCommand:
    ["/usr/local/bin/app","schedule:run"]`, CronJob completed + `heartbeat`
    event, `POST .../schedule` printed `fixture:heartbeat` and `inspire`.
  - `loop883-workers` ran `queue:work --queue=default`; queued
    `stock-queued` processed; failed `stock-fail` recorded (`failed_jobs: 1`)
    then `queue:retry all` + worker produced `stock-fail-retried`
    (`failed_jobs: 0`).
  - staged `FIXTURE_RELEASE=stock-v2` + deploy 427 -> `/fixture` `stock-v2`;
    rollback `{"release":426}` -> deployment 428 -> `stock-v1`.
  - preview 88 PR 1 branch `preview-branch` `database_branch: true` copied
    `loop883_go` -> `loop883_go_pr_1`, deployment 429 succeeded, preview `/up`
    200 + frontend asset + `/fixture` copied events; `preview-only-883` stayed
    on branch; delete 204 dropped branch DB and host returned 404.
  - scale-to-zero `sleep_timeout_seconds=20` + scheduler off: gateway idle
    watcher set CR `replicas: 0`; wake `/up` **200 in 2s**, `/fixture` healthy,
    CR `replicas: 1`.
  - cleanup: app 204, `loop883_go` dropped, no loop883 CRs/Jobs/CronJobs/
    secrets/pods, Zot manifests deleted (catalog `[siren, stratus/buildkit,
    stratus/go, stratus/php, stratus/rust]`), node images removed, git daemon
    stopped/temp cleaned; 6 default pods, 0 Jobs/CronJobs, apps `[siren]`,
    health 401/200, staging HTTP/HTTPS 200, disk **4.6 GiB** free `/`.
- **Checks:** `scripts/test-go-image.py`, `make docs-check`. Next: temporary
  Hetzner fresh-host acceptance on the published v0.3.0/v0.4 image base, then
  Phase 11 release prep (`docs/39`).

## Laravel Go runtime Phase 9 managed Reverb and WebSockets (2026-12-22, loop 882)

- **Control plane / fixture:** `reverb_command` serves `/usr/local/bin/app
  reverb:start` for `laravel-go` (test added); managed Reverb injects all 17
  `BROADCAST_CONNECTION`/`REVERB_*`/`VITE_REVERB_*`/`PUSHER_*` variables and
  adds `STRATUS_REVERB_INTERNAL_HOST` to the CR hosts when set. Go fixture
  `/fixture` reports `reverb_aliases` (17 keys), `reverb_configured`,
  `reverb_host`, `reverb_scheme`, `pusher_host`, `broadcast_connection`;
  `GET /fixture/broadcast?event=&channel=&message=` publishes immediately via
  the configured broadcaster (`broadcast.SendNow`, `private-` prefix
  supported); `routes/channels.go` authorizes private `fixture.demo` at
  `POST /broadcasting/auth` and refuses other rooms; bootstrap wires
  `Routes.Channels`. Fixture tests, READMEs, and `scripts/test-go-image.py`
  updated.
- **Live kind proof:** throwaway `loop882-go` (local git daemon commit
  `1120da0`) + external Postgres `loop882_go` attached as `loop882-db` + env
  `loop882-prod` (`loop882.siren.local`, 256Mi, `FIXTURE_RELEASE=reverb-v1`,
  database queue/cache/session): deploy 425 succeeded; `/fixture` before
  attach `reverb_configured: false` with all aliases false; control plane
  restarted with `STRATUS_REVERB_INTERNAL_HOST=stratus-gateway.default.svc.cluster.local`;
  `POST /api/environments/loop882-prod/reverb` (`host=ws.loop882-prod.siren.local`,
  allowed origins `127.0.0.1,loop882.siren.local`) returned 200 with Reverb CR
  command `["/usr/local/bin/app","reverb:start"]`, hosts `[ws..., internal]`,
  pod 1/1 log `Reverb running at ws://[::]:8080`, `ready_replicas: 1`; app pod
  rolled with all 17 env vars and `/fixture` `reverb_configured: true`,
  `reverb_scheme: http`, internal host; gateway WS probe (`101`, valid accept,
  `pusher:connection_established`, public + private subscribe, ping/pong,
  signed `/broadcasting/auth` grant vs 403) received app-side broadcasts from
  `/fixture/broadcast` on public `fixture` and private `private-fixture.demo`
  with payloads. Cleanup: detach 200 removed CR/Deployment/env keys, app 204,
  DB dropped, Zot manifest deleted (catalog `[siren, stratus/buildkit,
  stratus/go, stratus/php, stratus/rust]`), node image removed, git daemon
  stopped, control plane restarted without the override; 6 default pods,
  0 Jobs/CronJobs, apps `[siren]`, health 401/200, staging HTTP/HTTPS 200,
  disk **4.9 GiB** free `/`. Tests: control-plane **420** (+1), fixture
  `go test ./...` 11 (+3), `go vet`, `scripts/test-go-image.py`,
  `cargo fmt --check`, `make docs-check`. Next: Phase 10 stock starter fixture
  + full acceptance (`docs/39`).

## Laravel Go runtime Phase 8 previews and database branches (2026-12-22, loop 881)

- **Runtime-aware branch env:** `sync_database_aliases_for_runtime` (domain) and
  `preview_branches::apply_branch_database` (preview create + refresh) update
  branch `DATABASE_URL` + `DB_*` aliases while keeping Laravel Go's
  `DB_CONNECTION` empty (never injecting PHP's `pgsql`/`mysql` connection name);
  explicit app overrides preserved. PHP/Rust aliases unchanged.
- **Fixture:** `GET /fixture/record?event=<name>` inserts a fixture event
  directly for branch isolation proof; feature test + `test-go-image.py`.
- **Live kind proof:** throwaway `loop881-go` (`laravel-go`, local git daemon
  `main` `8078a90` / `preview-branch` `f7ed73a`) + external Postgres
  `loop881_go` attached as `loop881-db` + env `loop881-prod`
  (`loop881.siren.local`, 256Mi, `FIXTURE_RELEASE=main-v1`): deploy 422
  succeeded; PR 1 preview (`database_branch=true`, `pr-1.loop881.siren.local`)
  copied `loop881_go` -> `loop881_go_pr_1`, inherited `APP_KEY` secret, kept
  `DB_CONNECTION=""` with branch `DATABASE_URL`/`DB_DATABASE` and resources
  `["loop881-db"]`; deploy 423 succeeded from branch, `/up` 200, `/` showed
  `branch=preview`, `/fixture` `db_ok=true` events `["main-seed"]`;
  preview-only event stayed on branch; `POST /api/previews/86/database/refresh`
  created new generation from main, dropped old, rolled pod, showed
  `["main-seed","main-seed-2"]`; `DELETE /api/previews/86` 204 removed preview,
  derived env/secret, branch DB, host 404. Signed GitHub `pull_request` opened
  webhook (native build, no image override) created preview 87/deployment 424
  on `pr-2.siren.local` with branch `loop881_go_pr_2`, inherited
  `release=main-v1`, `branch=preview`, copied events; `closed` webhook deleted
  it. Cleanup 204: app gone, `loop881_go` dropped, no loop881 CRs/Jobs/PVCs/
  secrets, Zot manifests deleted (catalog `[siren, stratus/buildkit, stratus/go,
  stratus/php, stratus/rust]`), node images pruned, git daemon stopped, temp
  files removed; 6 default pods, 0 Jobs/CronJobs, health 200, staging
  HTTP/HTTPS 200, disk **5.0 GiB** free `/`. Tests: domain **73**, control-plane
  **419** (+1), fixture `go test ./...` 8, `test-go-image.py`, `cargo fmt
  --check`. Control plane rebuilt via watchdog on SSD (75.5 s), restarted
  detached. Next: Phase 9 Go Reverb/WebSockets (`docs/39`).

## Laravel Go runtime Phase 7 doctor rules and runtime summary (2026-12-22, loop 880)

- **Go version resolution:** `build::normalize_go_version`/`resolve_go_version`
  accept `1.27` and patch versions (`1.27.5` -> `1.27`), default `1.27`, reject
  unsupported `GO_VERSION` with **422** on build-plan/deploy preflight;
  `BuildRuntime::laravel_go_with` carries the base tag.
- **Go doctor rules:** blockers for `APP_DEBUG=true`, missing `APP_KEY`,
  unsupported `GO_VERSION`/`go.mod` `go` directive, `DB_CONNECTION=sqlite`;
  warnings for `SERVER_HOST`, `CACHE_STORE=memory` with scheduler enabled,
  replica-local state, local uploads, `BROADCAST_CONNECTION=log` + Reverb,
  missing `go.sum`/`package-lock.json`, missing `go.laravel.com` dependency,
  missing `go` directive, sensitive spec values; info guidance for Go build
  steps, queue/schedule, proxies. `repository_facts` fetches `go.mod`.
- **Runtime summary:** `RuntimeSummary.go_version` populated for Go and
  surfaced in OpenAPI/generated Rust client/dashboard/CLI (`go=1.27`)/MCP.
- **Negative fixtures:** `deploy/images/go/fixtures/negative/{unsupported-app,
  incomplete-app}` asserted by `scripts/test-go-image.py`.
- **Live kind proof:** throwaway `loop880-go`/`loop880-prod` bad env doctor
  blockers 1/warnings 2/info 3 (`unsupported_go_version`,
  `memory_cache_scheduler_locks`, `local_filesystem`), build-plan + deploy
  **422** (`Go version \`1.22\` ... use 1.27`), patched env doctor **ok** with
  `go_version: "1.27"`; `loop880-clean` build-plan
  `ghcr.io/flakolefluk/stratus/go:1.27-trixie` and CLI doctor
  `runtime=laravel-go | go=1.27 | ...`; `loop880-pinned` (`GO_VERSION=1.27.5`)
  normalized `1.27` with memory lock warning. Cleanup 204, apps `[siren]`,
  6 default pods, 0 Jobs/CronJobs, health 200, staging HTTP/HTTPS 200, disk
  **6.2 GiB** free `/`. Tests: domain **70**, control-plane **418** (+4),
  `test-go-image.py`, `types:check`/`build`, `docs-check`. Control plane
  rebuilt via watchdog on SSD and restarted detached with the local Go base
  override (`STRATUS_BUILD_BASE_IMAGE_GO=host.docker.internal:5050/stratus/go:1.27-trixie`).
  Next: Phase 8 Go previews and database branches (`docs/39`).

## Laravel Go runtime Phase 6 scheduler and wake capture (2026-12-22, loop 879)

- **Scheduler wake capture:** `runtime_commands::schedule_capture_command`
  picks PHP `php artisan schedule:list` vs Go `/usr/local/bin/app schedule:list
  --json` (Rust `None`); deploy capture now runs for both PHP and Go and is
  best-effort. `parse_schedule_list` in `crates/domain/src/schedule.rs` parses
  the verified `go.laravel.com v0.5.0` JSON array (`{"expression": ...}`,
  warning-prefix tolerant, deduped/validated) and falls back to the PHP
  text-table/plain-row parser. Go scheduler defaults remain
  `/usr/local/bin/app schedule:run` and `/usr/local/bin/app schedule:list`;
  doctor guidance names `UseCache("database")` + `CACHE_STORE=database` for
  `OnOneRunner`/`WithoutOverlapping`. Fixture adds
  `TestScheduleRunRunsHeartbeat`; READMEs and `scripts/test-go-image.py`
  updated.
- **Live kind proof:** throwaway `loop879-go` (git daemon commit `b507d38`) +
  external `loop879-db` (Postgres `loop879_go`) + env `loop879-prod`
  (`QUEUE_CONNECTION/CACHE_STORE/SESSION_DRIVER=database`, `scheduler: true`,
  `FIXTURE_RELEASE=v1`, 256Mi): deployment 421 succeeded (4 migrations);
  control plane logged `captured schedule wake times ... count=1`; CR stored
  `scheduleWakeTimes: ["* * * * *"]`, `schedulerCommand:
  ["/usr/local/bin/app","schedule:run"]`; status API showed wake times/count 1
  and `schedule_next_wake_at`; CronJob `loop879-prod-scheduler-*` ran
  `/usr/local/bin/app schedule:run`, `/fixture` returned events `["heartbeat"]`,
  `db_ok=true`, Go `go1.27.5` / framework `0.5.0`; `POST .../schedule` returned
  `/usr/local/bin/app schedule:list` and its Job log printed
  `fixture:heartbeat  * * * * *`; patching `scaleToZero: true, replicas: 0`
  woke the sleeping environment at the due cron (`spec.replicas=1`,
  operator `waking sleeping environment for scheduled task`).
- **Verification/cleanup:** domain **70**, control-plane **414**, fixture
  `go test ./...` 7 feature tests, `test-go-image.py`, `cargo fmt --check`.
  Rebuilt release control plane via watchdog on SSD (82 s), restarted detached
  with local Go override. Cleanup 204 (no loop879 resources/pods/Jobs/CRs),
  DB dropped, Zot manifest deleted (catalog `[siren, stratus/buildkit,
  stratus/go, stratus/php, stratus/rust]`), node image removed, git daemon
  stopped, temp/caches removed; 6 default pods, 0 Jobs/CronJobs, apps
  `[siren]`, health 200, staging HTTP/HTTPS 200, disk **6.2 GiB** free `/`.
  Next: Phase 7 Laravel Go doctor rules + runtime summary (`docs/39`).

## Laravel Go runtime Phase 5 queues, workers, failed jobs (2026-12-22, loop 878)

- **Queue commands/workers:** Go queues default to
  `/usr/local/bin/app queue:work --queue=<name>` (explicit overrides win);
  worker Deployments inherit environment sizing/security with 90 s grace
  (existing operator path verified live).
- **Queue restart:** `runtime_commands::queue_restart_command` (Go
  `/usr/local/bin/app queue:restart`, PHP `php artisan queue:restart`, Rust
  `None`); deploy and failed-health rollback run it as a best-effort one-shot
  Job with env/envFrom/pull secrets (warn on failure, never fail the deploy).
- **Failed jobs:** list still reads the shared `failed_jobs` table via psql;
  `laravel-go` retry/retry-all look up the UUID `job_id` and exec
  `/usr/local/bin/app queue:retry <job_id>` in a running environment app pod
  (`stratus.dev/environment=<env>`, container via `exec_container`), so the
  framework handles database/Redis/SQS payload and key layout; handler no
  longer requires `REDIS_URL` for Go. Redis queue purge also deletes Go's
  `:delayed`/`:reserved`/`:payloads`/`:attempts`/`:notify` companion keys.
- **Fixture:** `jobs/fixture_jobs.go` (`RecordFixtureEvent`,
  `FailFixtureEvent` fails once then records `<event>-retried`), registered in
  `bootstrap/app.go`; `GET /fixture/queue?event=&sleep=` and
  `GET /fixture/fail?event=` dispatch them; 6 SQLite feature tests.
- **Live kind proof:** throwaway `loop878-go` (git daemon commit `867e369`) +
  **managed** `loop878-db` (Postgres) + `loop878-cache` (Valkey) + env
  `loop878-prod` + queue `loop878-workers`: deployment 420 succeeded; worker
  command default verified; `/fixture/queue?event=queue-v1` processed;
  `/fixture/fail?event=fail-v1` produced `failed_jobs=1`, failed-jobs API
  listed the UUID row, `POST .../retry` returned
  `{"retried":1,"job_id":"…","queue":"default"}` and `fail-v1-retried`
  processed with `failed_jobs=0`; `retry-all` retried 2/2; depth 2 -> purge ->
  0; deploy 420 restarted the running worker via `queue:restart` (restart
  count 1). Cleanup 204; no loop878 pods/Jobs/CRs/PVCs/secrets; Zot manifests
  deleted (catalog `[siren, stratus/buildkit, stratus/go, stratus/php,
  stratus/rust]`), node fixture images removed, git daemon stopped, temp caches
  removed; 6 default pods, 0 Jobs/CronJobs, apps `[siren]`, health 200, staging
  HTTP/HTTPS 200, disk **5.5 GiB** free `/`. Control plane runs with
  `STRATUS_BUILD_BASE_IMAGE_GO=host.docker.internal:5050/stratus/go:1.27-trixie`
  (local override; restart without it to use the release pin). Tests:
  control-plane **413** (+3), fixture `go test ./...` 6, `test-go-image.py`,
  `cargo fmt --check`. Next: Phase 6 scheduler and wake capture (`docs/39`).

## Laravel Go runtime Phase 4 fixture + live build/deploy (2026-12-22, loop 877)

- **Fixture:** `deploy/images/go/fixtures/laravel-go-app` pins
  `go.laravel.com v0.5.0` (go.mod/go.sum), `/up`, `/`, `/fixture` (Go/framework
  versions, release, env, DB/migrations/events/failed_jobs, queue/cache/session,
  scheduler), `/api/version`; framework cache/jobs/sessions migrations plus
  `fixture_events`; `fixture:heartbeat` command scheduled every minute;
  SQLite-backed tests (SQLite driver appended only in `tests.New`; production
  bootstrap registers Postgres only so the Go build does not download
  `modernc.org/sqlite`). `scripts/test-go-image.py` snapshot-checks the fixture;
  fixtures README and `deploy/images/go/README.md` updated.
- **Live kind proof:** throwaway `loop877-go` (`laravel-go`, local git daemon
  commit `af65ef4`) + external Postgres `loop877-db`/Valkey
  `loop877-cache` + env `loop877-prod`: in-cluster build deployment 415
  succeeded with default `/usr/local/bin/app migrate --force` (4 migrations,
  tables present); HTTP/HTTPS `/up` 200; `/fixture` reported framework
  `laravel-go`, laravel `0.5.0`, go `go1.27.5`, `db_ok=true`, migrations 4,
  queue/cache `redis`, session `database`; deployment logs 200. Zero-downtime
  `FIXTURE_RELEASE` v1→v2 deployment 416 (496 v1 200s then 17 v2 200s, zero
  non-200), rollback to release 415 (53 v2 then 9 v1 200s, zero non-200),
  scale-to-zero (`sleep_timeout_seconds=30`) to 0 pods then first `/up` 200 in
  13s. Cleanup 204; DB dropped, Valkey db 6 flushed, Zot loop877 manifests
  deleted (catalog `[siren, stratus/buildkit, stratus/go, stratus/php,
  stratus/rust]`), temp files/caches removed; 6 default pods, 0 Jobs/CronJobs,
  health 200, staging HTTP/HTTPS 200, host disk **5.4 GiB** free `/` (kind node
  **4.8 GiB** free; first build failed on node disk full, fixed by test-only
  SQLite + `crictl rmi --prune`). `/tmp/stratus-cli` is absent; build it via
  watchdog if a loop needs the CLI. Next: Phase 5 queues/workers (`docs/39`).

## Laravel Go runtime Phase 3 deploy lifecycle wiring (2026-12-22, loop 876)

- **Runtime env defaults:** `services::environments::runtime_env_defaults`
  extends platform defaults (`APP_ENV`, `APP_DEBUG`, `APP_URL`) for Laravel Go
  with `APP_BASE_PATH=/workspace`, `SERVER_HOST=0.0.0.0`, `SERVER_PORT=8080`,
  and explicit empty `DB_CONNECTION` (Go treats `DB_CONNECTION` as a named
  connection lookup; empty keeps it on embedded `DATABASE_URL` while remaining
  overridable). Applied at environment creation, preview/webhook env, and
  deploy rollout for older environments.
- **APP_KEY lifecycle:** auto-generated at environment creation for all
  runtimes; `build::resolve_go_app_key` + `GO_MISSING_APP_KEY_MESSAGE` return
  **422** before enqueueing when `APP_KEY` is absent (honors pending staged env
  and `envFrom` secrets), Go doctor `missing_app_key` reuses the same message
  (`./app key:generate --show`), and deploy no longer silently generates a key
  for Go.
- **Resource aliases/doctor:** managed/external/preview `DATABASE_URL`/
  `REDIS_URL`/`DB_*`/`REDIS_*` aliases and explicit `QUEUE_CONNECTION`/
  `CACHE_STORE`/`SESSION_DRIVER`/`BROADCAST_CONNECTION` passthrough verified;
  doctor runtime summary reports Go commands/health path.
- **Verification:** domain 69, control-plane **410** (+3), `cargo fmt --check`;
  rebuilt release control plane via watchdog on
  `/Volumes/PortableSSD/stratus-release-target` (3.9 s), restarted detached.
  Live kind probe on deleted throwaway `loop876-go`/`loop876-prod`: CR env had
  Go defaults + explicit connection vars; deleting `APP_KEY` produced doctor
  `missing_app_key` blocker and deploy **422** (`./app key:generate --show`)
  with 0 deployments; restoring via `PUT /variables` cleared the blocker and
  reached commit-validation **422**; external db/cache secrets emitted URL +
  Laravel aliases; cleanup 204, 6 Running pods, 0 Jobs/CronJobs, health 200,
  staging HTTP/HTTPS 200, disk **2.5 GiB** free `/`. Next: Phase 4
  (`docs/39`).

## Laravel Go runtime Phase 2 (2026-12-22, loop 875)

- **Generated Dockerfile:** multi-stage in `crates/domain/src/build.rs` —
  `AS build` (`COPY --chown=1000:1000`, cache mounts `/go/pkg/mod`,
  `/tmp/go-build`, `/home/app/.npm` with `uid=1000,gid=1000`, optional
  `npm_token` BuildKit secret, temporary non-secret build `.env` for Vite,
  gated `npm ci`/`npm run build`, `CGO_ENABLED=0 go build -o app .`), and
  `AS runtime` copying only `/workspace/app` -> `/usr/local/bin/app`,
  `/workspace/public`, `/workspace/storage`; `BuildSpec.go_cache`.
- **Control plane:** Go plans apply `non_secret_build_env` and declare
  `npm_token`; deploy + preview scheduling fetch environment build env for Go
  like PHP; `STRATUS_BUILD_BASE_IMAGE_GO`/manifest pin unchanged.
- **Verification:** domain 69, control-plane 408, `fmt`, `test-go-image.py`;
  actual `docker build` of generated build-env Dockerfile compiled and served
  (`/up` 200, Vite-style output present, source/.env absent, uid 1000);
  rebuilt release control plane (watchdog SSD 80.8 s), restarted detached with
  local Go override; live `GET /api/applications/loop875-go/build-plan?environment=loop875-prod`
  on deleted throwaway app returned local Go base, multi-stage Dockerfile,
  temp `.env` with only non-secret `VITE_*`/`APP_URL`, `build_secrets`
  `["npm_token"]`, no secret values. Health 200, staging HTTP/HTTPS 200, 18
  Running pods, 0 Jobs/CronJobs, disk **2.4 GiB** free `/`. Next: Phase 3
  deploy lifecycle wiring (`docs/39`).

## Laravel Go runtime Phase 1 (2026-12-22, loop 874)

- **Image:** `deploy/images/go/Dockerfile` multi-stage — `golang:1.27-trixie`
  builder (NodeSource Node 26 + npm 12.2.3) into `debian:trixie-slim` runtime
  (ca-certificates/tzdata/git, copied Go + Node toolchain, npm/npx symlinks,
  non-root 1000:1000, `/workspace/{public,storage}`, `GOTOOLCHAIN=local`,
  `GOCACHE=/tmp/go-build`, `CGO_ENABLED=0`); README and
  `fixtures/expected-images.json`; `scripts/build-go-image.sh` (build, `--push`,
  `--load-kind`, `--node`) and `scripts/test-go-image.py`.
- **Release plumbing:** Images `go-base`/`go:1.27` selector, build/publish jobs
  with SBOM, secret scan, keyless sign/attest, Trivy vuln gate; release
  manifest base-image key `go` in `assemble-release.sh`, `verify-release.py`,
  `release-dry-run.sh`, publishing/dry-run tests, and control-plane
  `MANIFEST_BASE_IMAGES` (six entries, `go` -> `go:1.27-trixie`).
- **Verification:** built image (`go1.27.5`, Node `v26.15.1`, npm `12.2.3`,
  uid 1000); smoke Go app built `CGO_ENABLED=0` and served `/up` 200; pushed
  `127.0.0.1:5050/stratus/go:1.27-trixie` (`sha256:697e7b68…`) and loaded into
  kind; throwaway `loop874-go-smoke` pod printed Go/Node/npm as uid 1000 and
  was deleted. Offline tests: Go image, release publishing, verify-release,
  release dry-run, secret scan, action pins (97 refs), docs-check; control-plane
  lib tests **407**; `cargo fmt --check`. Rebuilt release control plane via
  watchdog on SSD (74 s), restarted detached; live 6-entry manifest pin check
  on deleted throwaway `loop874-go` build-plan returned pinned Go `base_image`;
  control plane restarted without manifest env and temp manifest removed.
  Stack healthy: 6 default pods, 0 Jobs/CronJobs, health 200, staging
  HTTP/HTTPS 200; Zot catalog includes `stratus/go`; disk ~2.6 GiB free on `/`.

## Laravel Go runtime Phase 0 (2026-12-22, loop 873)

- **Runtime value/spec:** `RuntimeKind::LaravelGo` (`laravel-go`) in
  `crates/domain/src/runtime.rs`; `packages/runtime-specs/laravel-go.yaml`
  (Go 1.27, Node 24/26, Go base image, `/up`, migrate, queue/schedule/reverb
  contracts, `base_image_manifest_key: go`).
- **Build-plan seam:** `BuildRuntime::LaravelGo` + `BuildSpec::laravel_go`
  with an initial single-stage Go Dockerfile (`ghcr.io/flakolefluk/stratus/go:1.27-trixie`,
  npm cache, `CGO_ENABLED=0 go build -o /usr/local/bin/app .`, runtime env),
  `plan_for_runtime` dispatch, `STRATUS_BUILD_BASE_IMAGE_GO` override,
  release-manifest key `go` (manifest entry in Phase 1).
- **Detection/validation:** GitHub detection reads `go.mod` and recognizes
  `go.laravel.com` (or legacy `github.com/laravel/go-framework`) as
  `laravel-go`; plain Go returns `go.mod does not require go.laravel.com`.
  Create/update/import accept `laravel-go`; unknown runtimes 422 listing all
  three.
- **Doctor/surfaces:** `diagnose_for("laravel-go", ...)` initial Go rules;
  runtime summary/defaults use `/usr/local/bin/app` for deploy, queue,
  scheduler, reverb; OpenAPI enums, CLI/MCP inputs, and dashboard labels/select
  include Laravel Go.
- **Verification:** domain tests 66, control-plane 407, CLI 6, MCP 7,
  `cargo fmt --check`, `npm run types:check` + `npm run build`,
  docs-check/chart-check. Rebuilt control plane via watchdog on SSD (2m18s),
  restarted detached, ran 2 pending dev migrations (`2027_03_20`, `2027_03_21`).
  Live kind probes on deleted throwaway `loop873-go`: create/update round-trip,
  build-plan Go base/Dockerfile, 422 invalid runtime, export/import preview
  `laravel-go` accepted + unknown 422, doctor runtime summary + Go checks;
  cleanup 204; disk ~5.0 GiB free `/`. Details in `docs/07`.

## Laravel Go runtime plan (v0.4) (2026-12-22, loop 872)

- Owner enabled Laravel Go as the v0.4 third runtime; added ADR-0013
  (`docs/adr/0013-laravel-go-runtime-order.md`) and the loop-sized plan
  `docs/39-laravel-go-runtime-plan.md` (Phases 0–11: runtime abstraction,
  Go 1.27/Node base image, build plan/Dockerfile, deploy lifecycle, committed
  fixture, queues, scheduler/wake capture, doctor, previews, Reverb, stock
  starter + fresh-host acceptance, release prep).
- Updated `docs/31` (v0.4 roadmap), `docs/10` (v0.4 row/order), `docs/30`
  (Laravel Go planned v0.4), README roadmap, and this handoff. Phase 0
  runtime abstraction shipped in loop 873.

## v0.3.0 release and acceptance host upgrade (2026-12-22, loop 871)

- Release prep: bumped all first-party versions/default image tags to `0.3.0`;
  added v0.3.0 release notes and v0.3 upgrade notes (retention-tier migration);
  regenerated Rust API client; CI `51098346272` green on `43803db8`; offline
  docs/chart/release/upgrade/dry-run/GHCR checks passed.
- Published: annotated tag `v0.3.0` on `43803db8e531cc54ed5f07c8713eca9d3b85c960`;
  Release workflow `51100214893` success; GitHub Release `Stratus 0.3.0` with
  7 assets; bundle verified offline (SBOM 779 components, secret scan clean
  over 768 files); GHCR `0.3.0` digests match manifest (chart `206e47c5…`,
  control-plane `9941a61d…`, operator `c5386772…`, gateway `b5589425…`,
  wake-proxy `ed99de5d…`, mcp `88b1d8a2…`).
- Host upgrade: DB backup `/root/stratus-backup-20261222T154710Z.sql` (sha256
  `b94c40d9…`), values backup `/root/stratus-values.yaml.bak-v030`; updated
  `/root/stratus-values.yaml` to v0.3.0 digests; `helm upgrade` to published
  chart `0.3.0` (digest `206e47c5…`, revision 16). Migration applied
  `retention_tier`/`usage_retention_days`; webhook secret hash unchanged
  (`ad3c3a4e…`); data preserved (1 app, 1 env, 13 deployments, 0 previews,
  149 audit rows, 1 token); production still `siren:manual-25`; console
  `/up` 200, `/api/health` version `0.3.0`, Siren `/`, `/feed`, `/up` 200.

## Cost model, scaled exports, and retention tiers (2026-12-22, loop 870)

- **Cost model:** `services/pricing.rs` prices API requests and compute,
  scheduler, queue, database, and cache usage in micro-USD; usage totals,
  applications, environments, dashboard, CLI, CSVs, OpenAPI, and Rust client
  include costs.
- **Exports at scale:** organization exports upload both usage and audit CSVs
  (`exports/organizations/<slug>/{usage,audit}/<date>.csv`); audit reads are
  batched without the 100k cap and streamed to temp files; S3 multipart upload
  handles files above 8 MiB.
- **Retention tiers:** organizations have `retention_tier`
  (`standard`/`extended`/`compliance`), `audit_retention_days`, and
  `usage_retention_days`, capped by platform max env vars; scheduled pruning
  is tier-aware and retention preview shows usage counts and effective windows.
- Acceptance host refresh: backed up control-plane DB and Helm values, then
  upgraded `stratus-acceptance` to published `stratus-0.2.0` chart and
  v0.2.0 digest-pinned images (revision 15; `/root/stratus-values.yaml`
  updated); health version `0.2.0`, console/Siren 200, webhook secret hash
  unchanged, backup at `/root/stratus-backup-20261222T152311Z.sql`.
- Verification: control-plane tests 401, CLI/MCP/API-client checks,
  `npm run types:check`, docs-check, chart-check.

## Fix fresh-host PHP acceptance findings (2026-12-22, loop 869)

- `crates/domain/src/build.rs`: double-quote build-time `.env` values (escape
  `\`/`"`), so values with spaces/quotes (e.g. `APP_NAME="PHP Acceptance"`)
  parse in Laravel dotenv and Composer's `artisan package:discover`; snapshot
  and control-plane build-plan test updated (`APP_NAME=Acme Corp`).
- `apps/control-plane/src/services/failed_jobs.rs`: select the database/cache
  container (`postgres`, `mysql`, `valkey`, `redis`, else first) for exec and
  Redis push, skipping managed exporter sidecars; unit test added.
- Chart: control-plane `pods/exec` RBAC now grants `get` + `create`;
  `stratus-build-cache` PVC is a `pre-install` hook with
  `helm.sh/resource-policy: keep` so `helm install --wait` does not block on
  the WaitForFirstConsumer PVC (persists across upgrades/uninstalls; delete
  manually to drop cache). Chart-check covers both; docs/12 updated.
- Verification: domain fmt/clippy/tests 64, control-plane fmt/clippy/tests 387,
  chart-check, docs-check; minimal helm hook install/upgrade `--wait` verified
  on kind. No Hetzner re-provisioning (acceptance host already deleted).

## Fresh-host PHP/Laravel acceptance on published v0.2.0 (2026-12-22, loop 868)

- Provisioned temporary Hetzner cpx32 `stratus-php-probe` (fsn1, Ubuntu
  24.04.5, 4 vCPU/8 GB/160 GB, IPv4 `5.75.231.159`) with temporary firewall;
  k3s v1.37.4+k3s1, Helm 3.22.2, cosign 3.1.7; verified published v0.2.0 OCI
  chart `sha256:1b777ff2…` + five release images keyless on the host and
  installed chart/images pinned by digest with ACME HTTP-01 (`stratus-acme`,
  traefik). Fresh install: 8 pods Running, console Let's Encrypt TLS
  (`/up` 200 `ssl_verify_result=0`), auth 401/200, `/api/health` version
  `0.2.0`, bootstrap admin token created.
- PHP acceptance: app `php-acceptance` (`php-laravel`, repository
  `flakolefluk/stratus`, branch `main`, `root_directory=deploy/images/php/fixtures/stock-laravel`),
  build-plan base `ghcr.io/flakolefluk/stratus/php:8.6-fpm-trixie`, managed
  Postgres `php-acceptance-db`, managed Valkey `php-acceptance-cache`, Horizon
  queue `php-acceptance-queue`, environment `production` on
  `php-acceptance.apps.5-75-231-159.sslip.io` (512Mi, scheduler, auto APP_KEY).
  Doctor 0 blockers / 1 warning / 3 info; runtime php-laravel 8.6 fpm.
  - Build finding: `APP_NAME=PHP Acceptance` broke Composer post-autoload
    (`Failed to parse dotenv file… [PHP Acceptance]`); with `PHPAcceptance`
    deploy 2 succeeded in 65s (`manual-2`, digest `sha256:a4241765…`).
  - Public app TLS (Let's Encrypt), `/up` 200, `/` 200, `/fixture` laravel
    13.48.0 / php 8.6.1 / release `realhost-v1` / db_ok / migrations 4 /
    config_cached / storage_writable / queue_connection redis / horizon true;
    deployment + environment log endpoints 200.
  - Scheduler CronJob on `manual-2` ran; event `scheduler` recorded.
  - Horizon processed `realhost-job`; `fixture:fail` produced `failed_jobs=1`;
    failed-jobs API failed with 503 WebSocket upgrade 403 (then 400 after a
    temporary `pods/exec` get rule; managed DB pods have postgres+exporter
    containers); retried via command `php artisan queue:retry all` → event
    `realhost-fail-retried`, failed_jobs 0.
  - FPM redeploy v2: 62/62 `/up` 200; rollback to release 2 succeeded in 12s;
    Octane (`OCTANE_WORKERS=7`): doctor workers 7 override, deploy 5 in 80s,
    85/85 `/up` 200, pod log `octane workers=7 (override)`, release
    `realhost-octane-v3`.
  - Scale-to-zero: CR patch scheduler=false/replicas=0/scaleToZero/sleep 5;
    0 pods; first `/up` 200 in 11.82s, pod ready, `/fixture` intact.
  - Preview PR #1 (branch main, database_branch): auto-built deployment 6 in
    24s, ready, Let's Encrypt host `/up` 200, `/fixture` release
    `preview-pr-1` with main events; preview-only event isolated from
    production; DB refresh replaced branch and reset events; delete preview
    204, host 404, derived env/pod gone.
  - Reverb injection: attached `production-reverb`, 12 `REVERB_*`/`PUSHER_*`
    env vars on the production pod; stock fixture lacks `laravel/reverb` so
    the Reverb process pod was not ready; detached cleanly. PHP Reverb E2E
    remains kind-verified (loops 794/795/820).
  - Cleanup: app deleted 204 (cascade); temporary server + firewall deleted;
    only `stratus-acceptance` remains; acceptance host healthy (console/Siren
    production/preview 200).
- Findings fixed in loop 869 (build `.env` quoting, failed-jobs exec container
  + `pods/exec` RBAC, `helm --wait` hook PVC); `docs/30` refreshed. Next v0.3
  work: cost model refinements, audit/usage export at scale/retention tiers,
  then v0.3 release prep.

## v0.2.0 release published (2026-12-22, loop 867)

- Annotated tag `v0.2.0` created on `9157f9d2bde111e7e24082b2d9793656213ad245`
  and pushed; Release workflow run `51055278907` success (validate tag, five
  multi-arch image publishes, signed chart publish, GitHub Release).
- GitHub Release `https://github.com/flakolefluk/stratus/releases/tag/v0.2.0`
  (`Stratus 0.2.0`, 7 assets, not draft/prerelease). Bundle downloaded to
  `/tmp/stratus-release-v0.2.0`; `scripts/verify-release.py --expect-version
  0.2.0 --expect-tag v0.2.0 --expect-commit 9157f9d2…` passed (SBOM 779
  components, secret scan clean over 765 files, 6 bundle files).
- GHCR `0.2.0` digests match manifest: control-plane `c5ae33d0…`, operator
  `b8d865d8…`, gateway `a2aa432b…`, wake-proxy `eec23c5a…`, mcp `316c909f…`,
  chart `1b777ff2…`. Keyless signatures verified; SBOM attestations verified
  for chart and control-plane with `release.yml@refs/tags/v0.2.0`.
- `make ghcr-rehearsal` passed for chart/images `0.2.0`: digest-pinned chart
  installed in throwaway kind namespace, all pod images digest-pinned,
  operator/wake-proxy smoke pods started, console `/up` 200, `/api/health`
  200 `{"status":"ok","database":true,"organizations":0,"version":"0.2.0"}`,
  gateway 404 for unknown host, cleanup removed release/namespace/database.
- Acceptance host untouched (still running `f08b7f2` build, Siren
  production/preview 200); no temporary servers remain.

## Second-host upgrade rehearsal and multi-node/HA validation (2026-12-22, loops 865-866)

- **Second-host upgrade rehearsal (loop 865):** added
  `scripts/rehearse-upgrade-host.sh` (`make upgrade-rehearsal-host`) and ran
  it on a temporary Hetzner cpx22 (`stratus-upgrade-probe`, fsn1, Ubuntu
  24.04.5, 2 vCPU/4 GB/80 GB, IPv4 `167.233.19.98`). Published v0.1.0 chart
  `sha256:3cacd414…` + all five release images verified keyless on the host;
  fresh install `100 migrations ran.`; org/app/token/org secret seeded; backup
  113,960 bytes restored into `stratus_restore` (49 public tables, row counts
  match); phase A `No pending migrations found.` with main `cefcf63` images
  (`67a81576…` control-plane, `ca90d816…` gateway, `9611a6e2…` wake-proxy) and
  rollback to v0.1.0 digest with data/keys intact; phase B simulated pending
  `2027_02_26_000000_add_edge_namespace_to_clusters_table` → `1 migration
  ran.` and forward-only rollback; release/namespace cleaned up. The temporary
  host was deleted after the run.
- **HA code + chart (`8a0053a`):** operator Lease-based leader election
  (`coordination.k8s.io/v1`, lease `<release>-operator`, `POD_NAME`/
  `POD_NAMESPACE`, `STRATUS_OPERATOR_LEADER_ELECTION` default on, 15s lease /
  5s renew / 2s retry, graceful controller shutdown on loss; 8 unit tests);
  chart lease RBAC/env + `operator.leaderElection` + `postgres.instances` +
  HA README/chart-check; control-plane 43 schedule tasks use database cache
  locks (`use_cache("database")` + `on_one_runner` + `without_overlapping`).
- **Multi-node/HA validation (loop 866):** temporary 3-node k3s
  v1.37.4+k3s1 embedded-etcd cluster (`stratus-upgrade-probe` 167.233.19.98,
  `stratus-ha-node-1` 2.28.97.246, `stratus-ha-node-2` 5.75.231.159) running
  chart 0.2.0 + main images at `8a0053a` (control-plane `904f3dbf…`, operator
  `1c757f90…`, gateway `ca90d816…`, wake-proxy `9611a6e2…`, mcp `e9757d44…`)
  with `postgres.instances=3`, control-plane/gateway/operator/mcp replicas=2,
  PDBs, topology spread, operator leader election. Verified: CNPG 3/3 one per
  node; operator lease failover 47s graceful / 14s abrupt with reconciliation
  by the new leader; deleting Postgres primary promoted a standby with
  API/data/secrets intact; stopping a node kept API 200 and rescheduled
  workloads, then deleting the primary while the node was down promoted the
  sole surviving replica; restarting the node restored 3/3 CNPG; scaled CNPG
  controller-manager to 2 replicas; 43/43 scheduled tasks report
  `on_one_server: true`. All temporary servers/firewalls deleted and
  acceptance firewall restored to its original three rules.
- **Released in loop 867:** `v0.2.0` tag/Release published and verified.
  Remaining non-release blockers: public DNS-01 (domain/DNS creds), real-cloud
  metadata denial (egress-enforcing cloud node), shared Reverb presence
  (upstream crate), Terraform provider release/listing (tag/registry),
  vulnerability exceptions (time-gated).

## v0.2.0 release preparation (2026-12-22, loop 864)

- Bumped all first-party versions/default image tags to `0.2.0`: workspace and
  standalone Cargo manifests/locks, CLI/MCP/control-plane, OpenAPI + Rust/TS
  client metadata, `deploy/helm/stratus` + `deploy/helm/gateway` charts and
  README examples, `deploy/install/k3s.sh` default tag, dashboard fallback
  version, and release/install/rehearsal tests.
- `scripts/rehearse-upgrade.sh` now derives the target chart version
  (`STRATUS_UPGRADE_V02_VERSION`, default `0.2.0`) instead of hardcoding a
  0.1.0→0.2.0 sed; `scripts/test-upgrade-rehearsal.py`,
  `test-release-publishing.py`, `test-release-dry-run.py`,
  `test-ghcr-rehearsal.py`, `test-k3s-installer.sh`, `chart-check.sh` updated.
- Added v0.2.0 release notes in `docs/18-release-notes.md`, refreshed
  install/upgrade/publishing docs, regenerated `CHANGELOG.md`.
- Verification: CI `50965350608` green on `0daff6d` (after fixing
  `test-k3s-installer.sh` tag assertion; first prep CI `50963822309` failed
  only there); `docs-check`, `chart-check`, release publishing/upgrade/dry-run/
  GHCR rehearsal tests pass; `make upgrade-rehearsal` passed live on kind with
  published v0.1.0 chart/images (cosign-verified) and current `0.2.0` chart:
  backup/restore, no-op migrate (`No pending migrations found.`) + rollback,
  simulated pending migration + forward-only rollback; cleanup complete.
- Commits: `cefcf63` Prepare v0.2.0 release; `0daff6d` test tag fix;
  `c0219bd` handoff docs. **No `v0.2.0` tag or Release exists yet.** Second-host
  upgrade rehearsal and multi-node/HA validation were completed afterwards in
  loops 865-866 (`8a0053a` + docs), so only the owner-gated tag/Release
  remains.

## Roadmap and gap inventory refresh (2026-12-22, loop 863)

- Docs-only loop: refreshed `docs/31-roadmap.md` for the released `v0.1.0`,
  the published-chart upgrade rehearsal, real-host acceptance, supply chain,
  and optional follow-ups; marked completed v0.2 items (multi-arch images +
  digest pinning, bundled Zot/BuildKit install path, control-plane Postgres
  backup/restore + sealing-key rotation drill, per-application approval
  webhooks, environment compute attribution, kind upgrade rehearsal) and
  recorded HA + second-host rehearsal as blocked and v0.2.0 release prep as
  owner-approval-gated.
- Aligned `docs/10-feature-gap-inventory.md` to loop 863 (v0.1.0 released,
  tag/Release row done with evidence, blocked table and suggested order
  updated), added the loop 863 docs/07 record and `docs/19` index rows for
  loops 856-863.
- Files: `docs/31-roadmap.md`, `docs/10-feature-gap-inventory.md`,
  `docs/07-m1-cluster-validation.md`, `docs/19-verification-index.md`,
  `docs/08-current-state.md`. No source or service changes. Verification:
  `make docs-check` green; live state unchanged (6 default pods, 0 Jobs,
  0 CronJobs, `/up` 200, `/api/health` 401/200 `{"status":"ok",
  "database":true,"organizations":1,"version":"0.1.0"}`, staging HTTP/HTTPS
  200, disk ~5.2 GiB free on `/`). Next candidate: none unblocked — wait for
  owner decisions/hardware (v0.2.0 release approval, second host + Postgres HA
  operator, domain/DNS, real cloud node, upstream Reverb presence).

## Upgrade rehearsal against published v0.1.0 (2026-12-22, loop 862)

- `scripts/rehearse-upgrade.sh` now defaults to
  `STRATUS_UPGRADE_V01_SOURCE=published` (published OCI chart
  `ghcr.io/flakolefluk/stratus/charts/stratus:0.1.0` resolved by digest,
  five release images digest-pinned/keyless-verified with release-tag identity,
  explicit external Postgres/Valkey values, auth disabled only for the probe).
  Published images are retagged `v0.2` for the upgrade phase; local repo-chart
  path remains via `STRATUS_UPGRADE_V01_SOURCE=local`.
- Live kind run passed: chart `sha256:3cacd414…` + all 5 images verified;
  v0.1 fresh install `100 migrations ran.`; backup 113,962 bytes restored (49
  public tables, row counts match); phase A no-op migrate (`No pending
  migrations found.`) + rollback; phase B simulated pending
  `2027_02_26_000000_add_edge_namespace_to_clusters_table` (`1 migration ran.`)
  + rollback leaves schema migrated; cleanup removed release/namespace/DBs/
  retags. No Rust rebuild or service restart.
- Added `scripts/test-upgrade-rehearsal.py` offline suite (published/local/
  skip-signature/invalid-source cases) wired into `scripts/ci-local.sh` and
  `.github/workflows/ci.yml`; docs 07/20/23/28 updated.
- Local live checks after loop: control plane + operator running detached,
  6 default pods, 0 Jobs, health 401/200, staging HTTP/HTTPS 200, Zot catalog
  unchanged, host disk ~5.2 GiB free. Next candidate: `docs/31-roadmap.md`
  refresh.

## Real-host Siren acceptance handoff (2026-12-22, loop 861)

**Release:** **v0.1.0 published** on 2026-12-22 from commit `82a0acf`
(annotated tag `v0.1.0`); Release workflow run `50945452319` success; GitHub
Release `https://github.com/flakolefluk/stratus/releases/tag/v0.1.0`
(`Stratus 0.1.0`, 7 assets). Release manifest/bundle verified offline
(`verify-release.py`), GHCR `0.1.0` tags match manifest digests, and
`make ghcr-rehearsal` passed against the release chart/images. Post-release
main includes a rehearsal-script fix (auth-required smoke install + release
cosign identity) and verification docs. Details in `docs/07`; `docs/23` all
gates checked.

**Repo:** `main` at `812f1a7` (post-release rehearsal fix + verification docs)
on top of release commit `82a0acf`; release workflow `50945452319` green, CI
`50943943739` green on the release commit and CI `50947042952` green on
`812f1a7`. Local target dirs were cleaned (local disk ~5.2 GiB free; rebuild
with the watchdog/shared target dir). Local kind stack healthy. Local cosign
3.1.7 installed via Homebrew; release bundle downloaded to
`/tmp/stratus-release-v0.1.0`.

**Live host (upgraded, verified):** Hetzner CX23 `stratus-acceptance`, IPv4
`49.12.105.22`, fsn1, Ubuntu 24.04.5, 2 vCPU / 4 GB + 2 GiB swap, 40 GB disk.
SSH `~/.ssh/stratus_hetzner`; Hetzner token
`~/.config/stratus/hetzner-token`; GitHub PAT
`~/.config/stratus/github-token`; Stratus admin API token id 1
`acceptance-admin` at `/tmp/stratus-host-token` (only token left). Dashboard
password `/root/stratus-acceptance-password`; explicit Helm values at
`/root/stratus-values.yaml` (no explicit `secrets.githubWebhookSecret`; Helm
auto-generates and preserves the 64-char secret in `stratus-secrets`; local
copy at `/tmp/stratus-github-webhook-secret`; `secrets.githubToken` is set to
the organization GitHub PAT for PR comments; `build.cache.maxMb: 5000`);
host repo `/root/stratus` at `f08b7f2`; Helm release `stratus` in
`stratus-system` at revision 15 running published chart `0.2.0` with
control-plane `sha256:c5ae33d0…`, operator `sha256:b8d865d8…`, gateway
`sha256:a2aa432b…`, mcp `sha256:316c909f…`, wake-proxy `sha256:eec23c5a…`;
`/root/stratus-values.yaml` pinned to those v0.2.0 digests (backup at
`/root/stratus-values.yaml.bak-loop870`; control-plane DB backup
`/root/stratus-backup-20261222T152311Z.sql`); GitHub webhook id `728043352` on
`flakolefluk/siren` for `pull_request` + `push`, auto-managed by Stratus
(`stratus previews-setup siren`).
Build cache `default/stratus-build-cache` is bounded by the new per-build
prune (`buildctl prune --keep-storage 5000`) and six-hourly safety prune;
currently ~4.4 GiB, host root ~6.1 GiB free. Siren PR #1 preview is ready with
`siren:manual-23` (deployment 23), root `/` 200, PR comment updated to
`Status: ready · cdd43ca`. Push-deploy test environment and branch were
removed after verification. The Hetzner release was refreshed in loop 870 to
the published v0.2.0 chart and digest-pinned images (revision 15); webhook
secret hash unchanged and console/Siren healthy.

**URLs:** console `https://console.apps.49-12-105-22.sslip.io` (Let's Encrypt,
ACME HTTP-01 `stratus-acme`, placeholder email `stratus-acceptance@sslip.io`);
Siren `https://production.apps.49-12-105-22.sslip.io` (`/siren` 200, ETag/304,
`/up` 200, `/api/version` 200); Reverb `wss://ws.apps.49-12-105-22.sslip.io`
(auto cert + verified `IncidentUpdated`). Org `stratus-acceptance`, app
`siren`, env `production` with managed `siren-db` (pgvector), `siren-cache`,
`siren-queue`, `production-reverb`, env `QUEUE_CONNECTION=redis`,
`CACHE_STORE=redis`, `SESSION_DRIVER=database`, `SEARCH_ENGINE=database`,
`BROADCAST_CONNECTION=reverb`; doctor `0 blockers / 0 warnings / 2 info`.
Temp acceptance tokens 2–6, previews, backups, webhook sink, completed test
Jobs and stale `default`-namespace certs/secrets were cleaned up. BuildKit
cache reuse is fixed (~2 min warm builds); 8 GB RAM recommended for cold Rust
builds.

**Verified fresh-host acceptance:** chart auth required (401 unauth/invalid
token), operator/control-plane RBAC, scheduler sidecar and scheduled runs,
auto cert backfill (env/preview/Reverb), preview without manual APP_URL/cert,
backup schedule/create/verify/restore, Reverb public TLS WS + broadcast,
agent deploy/action approvals, agent decision blocked, destructive gate,
client pin, budget exhaustion, usage attribution, signed approval webhooks,
signed no-login approval page, remote MCP profiles read/deploy/admin, live
build logs, cancel cleanup, and Siren acceptance. Details in `docs/07`;
`docs/23` acceptance gates are all ticked, including the v0.1.0 release.

**v0.2 status:**
- Feature scope (`docs/01`, `docs/10`) is complete and verified: workers/queues,
  scheduler, Postgres/Valkey, env/secrets, S3, health/rollback, hooks/webhooks,
  previews, backup/restore; `docs/10` says **no remaining gap**.
- `docs/31-roadmap.md` and `docs/10-feature-gap-inventory.md` are refreshed to
  loop 863: v0.1.0 is recorded as released, completed v0.2 items are marked
  done (multi-arch images/digest pinning, Zot/BuildKit install path,
  control-plane backup drill, per-app approval webhooks, env compute
  attribution, kind upgrade rehearsal), and remaining items are listed as
  blocked.
- Remaining for a v0.2.0 release: tag/Release workflow/bundle verification
  (owner go-ahead). Version bump/release notes/CHANGELOG/CI are done, and
  second-host upgrade + multi-node/HA validation are done (loops 865-866).
- Blocked: owner domain + DNS creds (DNS-01), real cloud node with egress
  enforcement (metadata denial), upstream `laravel-rust-reverb` Redis
  presence, Terraform provider release/listing (release gate + registry
  submission), vulnerability exceptions (time-gated).

**Next actions (unblocked):**
1. ~~Refresh `docs/31-roadmap.md` to mark completed v0.2 items and record v0.1.0
   as released; align `docs/10`~~ Done loop 863 (also indexed loops 856-863 in
   `docs/19`).
2. ~~Run/update `make upgrade-rehearsal` against the published v0.1.0 chart
   (kind)~~ Done loop 862; second-host real-host rehearsal done loop 865;
   multi-node/HA validation done loop 866.
3. ~~v0.2.0 release~~ **Released 2026-12-22** (tag `v0.2.0` on `9157f9d2`,
   Release workflow `51055278907`, bundle + GHCR digests + `make
   ghcr-rehearsal` verified; loop 867).
4. ~~Fresh-host PHP validation on Hetzner (v0.3 preview)~~ Done loop 868;
   findings fixed loop 869; ~~cost-model refinements and audit/usage
   export/retention tiers~~ done loop 870; ~~v0.3.0 release and acceptance host
   upgrade~~ done loop 871; ~~v0.4 Laravel Go plan~~ done loop 872;
   ~~v0.4 Phase 0 (Laravel Go runtime abstraction)~~ done loop 873;
   ~~v0.4 Phase 1 (Go base image)~~ done loop 874; ~~v0.4 Phase 2 (Go build
   plan + generated Dockerfile)~~ done loop 875; ~~v0.4 Phase 3 (Go deploy
   lifecycle wiring)~~ done loop 876; ~~v0.4 Phase 4 (committed Go fixture +
   live build/deploy/rollback/scale-to-zero wake)~~ done loop 877;
   ~~v0.4 Phase 5 (Go queues, workers, failed jobs, deploy/rollback queue
   restart)~~ done loop 878; ~~v0.4 Phase 6 (Go scheduler and wake capture)~~
   done loop 879; ~~v0.4 Phase 7 (Go doctor rules + runtime summary)~~ done
   loop 880; ~~v0.4 Phase 8 (Go previews and database branches)~~ done loop
   881; ~~v0.4 Phase 9 (Go managed Reverb + WebSockets)~~ done loop 882;
   ~~v0.4 Phase 10 stock starter fixture + full kind acceptance~~ done loop
   883; ~~CI remediation + Go fixture x/net bump~~ done loop 884; ~~temporary
   Hetzner fresh-host Laravel Go acceptance on main images~~ done loop 885
   (temporary host deleted); ~~staged runtime-default removal fix~~ done loop
   886; ~~v0.4.0 release prep~~ done loop 887; ~~owner approval, tag `v0.4.0`,
   Release workflow, bundle/GHCR verification, acceptance host upgrade with
   data preserved~~ done loop 888. **Next:** no unblocked v0.5 scope; choose
   optional follow-ups or unblock upstream/DNS/cloud items.
   Upstream Redis-backed Reverb presence; Siren PR #1 is still open with
   preview ready (`siren:manual-23`) — merge/close when desired (merge
   triggers the verified push deploy).
5. When the Hetzner host is no longer needed, delete the server + Primary IPv4
   and revoke Hetzner/GitHub/Stratus tokens.

**Verification snapshot:** v0.2.0 release workflow `51055278907` success;
CI `51074400515` and Images `51074400700` green on `3f96b970`;
`verify-release.py` passed on the v0.2.0 bundle; GHCR `0.2.0` digests match
the manifest; `make ghcr-rehearsal` passed; fresh-host v0.2.0 PHP acceptance
and fix verification recorded in loops 868-869; cost model, scaled exports,
and retention tiers in loop 870; v0.3.0 release workflow `51100214893` success
and acceptance host upgraded in loop 871; domain tests 64, control-plane tests
401, docs-check and chart-check green. Laravel Go fixture tests 4 +
`test-go-image.py` and live kind build/deploy/rollback/scale-to-zero wake in
loop 877; Go queue worker/failed-job retry/retry-all/depth+purge/queue-restart
live proof in loop 878 (control-plane 413, fixture 6; host disk 5.5 GiB free);
Go scheduler `schedule:list --json` capture, CronJob heartbeat, and sleeping
wake proof in loop 879 (domain 70, control-plane 414, fixture 7; host disk
6.2 GiB free); Go Phase 7 doctor rules, `GO_VERSION` 422/normalization,
`go_version` runtime summary, and negative fixtures in loop 880 (domain 70,
control-plane 418; host disk 6.2 GiB free); Go Phase 8 previews and database
branches in loop 881 (domain 73, control-plane 419, fixture 8); Go Phase 9
managed Reverb + WebSockets in loop 882 (control-plane 420, fixture 11; live
gateway WS subscribe/ping-pong/publish fan-out on public and private channels;
host disk 4.9 GiB free). Go Phase 10 stock starter fixture + full kind
acceptance in loop 883 (stock-go `go test ./...` 7, `scripts/test-go-image.py`,
live in-cluster npm/Vite Plus + Go build, frontend assets, queue retry,
scheduler capture/CronJob, preview branch DB, redeploy/rollback, 2s wake,
doctor 0 blockers; host disk 4.6 GiB free).

## BuildKit cache reuse fix (2026-12-21, loop 859)

- Root cause: Laravel Rust `.cargo/config.toml` sets
  `build-dir = "{cargo-cache-home}/build/laravel-rust"`, so compiled deps live
  in `/usr/local/cargo/build`, which was not a BuildKit cache mount. Added the
  mount (`25555f9`), buildkitd GC caps (`e50c988`), per-build
  `buildctl prune --keep-storage` (`f08b7f2`), chart `build.cache.maxMb`
  (default 5000 MB), six-hourly safety prune, and runtime-spec/tests/docs.
- Live verified on Hetzner: cold deployment 20 ~14m43s build; warm deployment
  21 ~2m7s build (~2m35s total) with `siren:manual-21` ready and PR comment
  updated; deployment 23 after per-build prune ~2m8s build, `siren:manual-23`
  ready, preview `/` 200, comment `Status: ready · cdd43ca`, cache ~5.5 GiB
  with host `build.cache.maxMb: 5000` verified in `stratus-config`. Details in
  `docs/07`.

## Automated GitHub webhook setup (2026-12-21, loop 858)

- `da3faf3` adds `POST /api/applications/{application}/previews/webhook` and
  `stratus previews-setup <application>` to create/update the GitHub webhook
  via the org token (`pull_request` + `push`), auto-registers it when GitHub
  connects or an application repository is set/created/picked, normalizes
  GitHub clone URLs for matching, and makes Helm auto-generate and preserve
  `GITHUB_WEBHOOK_SECRET` when `secrets.githubWebhookSecret` is empty. Live
  verified on Hetzner: repository update auto-patched hook `728043352` in
  place; explicit API + CLI returned `updated`; removing the explicit secret
  and running `helm upgrade` preserved the secret hash; redelivered webhook
  returned 200. Instructions: `docs/11` (automated setup + manual fallback),
  `docs/12` (fresh install), `docs/16` (API/CLI), CLI README.
- PR comments enabled: `secrets.githubToken` is set on the host to the
  existing organization GitHub PAT (user `flakolefluk`), injected as
  `STRATUS_GITHUB_TOKEN`; temporary Siren PR #3 verified comment posting
  (`Status: building · 0401341`) and update to `Stratus preview removed.` on
  close. Siren PR #1 still has no comment (it predates the token; next push
  will post one).

## Native PR previews + deploy-on-push (2026-12-21, loop 857)

- Stratus now builds PR branches itself from signed GitHub webhooks instead of
  requiring a prebuilt image: `opened`/`reopened`/`synchronize`/`ready_for_review`
  enqueue a `preview` deployment for the derived preview environment, build
  with the application's runtime/root/commands/repository, roll out the image
  through the Preview CR, record status/failure/build logs, cancel superseded
  builds, and delete the preview on `closed`. Fork PRs are skipped by default
  (`STRATUS_PREVIEW_ALLOW_FORKS`); GitHub `push` deploys matching non-preview
  environment branches by default (`STRATUS_GITHUB_DEPLOY_ON_PUSH`). Chart
  exposes `secrets.githubWebhookSecret`/`secrets.githubToken`; default preview
  host is `pr-{n}.<STRATUS_PREVIEW_HOST_SUFFIX or STRATUS_BASE_DOMAIN>`.
- Live verified on Hetzner: Siren PR #1 `feat/root-status-page` preview
  `https://pr-1.apps.49-12-105-22.sslip.io/` is `ready` with
  `siren:manual-16` (built automatically from `d635339`, deployment 16); live
  build logs streamed via `/api/deployments/16/logs`; root `/feed` 200; PR #2
  close test removed its preview, derived env, and build Job. Details in
  `docs/07`. No `STRATUS_GITHUB_TOKEN`/`secrets.githubToken` set on host yet.
- Build cache issue: `default/stratus-build-cache` reached 12 GiB and caused
  node DiskPressure during rollout 16; cleared cache + restarted k3s; left
  `docs/10` follow-up open.

## Siren root-status-page PR preview (2026-12-21)

- Siren PR **#1** opened: `https://github.com/flakolefluk/siren/pull/1`
  (`feat/root-status-page`, commit `43f1714`) moves the default team status
  page to `/`, keeping explicit `/{team}` aliases. Targeted tests passed
  locally; GitHub Actions did not start due to the private repo account's
  GitHub billing/spending-limit block.
- Live preview: `https://pr-1.apps.49-12-105-22.sslip.io/` (root status page,
  `/feed`, `/events?once=1`, `/incidents/1` all 200, valid TLS; shared
  production DB; image `siren:manual-14` built from the PR branch; temporary
  environment `root-pr-build` deleted). Preview remains until deleted/TTL.
- Stratus hotfix `9b25b30`: startup deployment recovery was running in every
  `schedule:run` child process and cancelling active deployments; now limited
  to the bare HTTP server process. Control-plane rebuilt
  (`sha256:3f2dceb8…`) and host upgraded. This bug blocked deployment 13
  before the fix; deployment 14 built and succeeded.
- Merging PR #1 only updates GitHub `main`; Stratus does not auto-deploy on
  merge. Trigger production deploy afterward (preview deletion manual/TTL).

## Compaction checkpoint

> Snapshot after **843 loops**. Loops 610-633 completed multi-cluster end to
> end, closed the egress-enforcement proof, finished route telemetry, added
> ACME issuance, completed the MySQL/Postgres story, and verified a CNPG
> install. Loops 634-649 implemented the agent-first program (ADR-0010) end to
> end:
>
> - **610** application `cluster` + deploy/env/secret/command routing
> - **611** Terraform `stratus_application.cluster`
> - **612** managed databases/caches/queues/buckets/backups/users routed
> - **613** org-secret replication, managed Reverb, previews
> - **614** routed hosts at the edge; full Siren served with a routed database
> - **615** real second kind cluster; cross-cluster env/command/cache verified
> - **616** per-cluster edge gateway (`gateway_url`, chart, routes metadata)
> - **617** remote-edge TLS sync + gateway auto-roll
> - **618** egress policies proven enforced on Calico
> - **619** cluster health probes the edge gateway
> - **620** route traffic aggregated from every registered edge
> - **621** ACME certificates via a chart-managed cert-manager issuer
> - **622** bundled MySQL provisioning (server, URL, guards)
> - **623** MySQL stats, activity, terminate, and user management
> - **624** MySQL slow queries, parameters, and maintenance
> - **625** MySQL backups, restore, verify, clone, and schedules
> - **626** MySQL Prometheus metrics sidecar
> - **627** PostgreSQL Prometheus metrics sidecar
> - **628** MySQL 8.0/8.4 version selection
> - **629** local-image second-release install smoke test
> - **630** `make hosts` for browser access
> - **631** backup Job pod cleanup
> - **632** dedicated MySQL exporter user
> - **633** bundled Postgres install through CNPG
> - **634** ADR-0010 agent-first interface and security model
> - **635** remote MCP over Streamable HTTP with bearer auth
> - **636** MCP effect annotations, confirm, and dry-run
> - **637** `/llms.txt` agent discovery and quickstart
> - **638** control-plane effect policy and agent tokens
> - **639** capability scopes and token budgets
> - **640** digest-bound approvals
> - **641** action approvals for agent tokens
> - **642** MCP tool profiles
> - **643** approval notifications and dashboard count
> - **644** MCP client setup command
> - **645** organization API request budgets
> - **646** client attribution
> - **647** approval resources and review prompt
> - **648** signed approval pages without login
> - **649** token rotation overlap
> - **650** API usage attribution per token and client
> - **651** bulk approval decisions
> - **652** approval webhook delivery
> - **653** API usage spike alerts
> - **654** token client binding
> - **655** usage page organization scoping
> - **656** approval inbox filters and pagination
> - **657** organization API budget warnings
> - **658** MCP fleet usage resources and prompt
> - **659** token inventory request counts
> - **660** approval webhooks through the retrying delivery log
> - **661** Siren end-to-end regression with an agent deploy token
> - **662** agents cannot decide approvals
> - **663** per-token rate limits
> - **664** approval reminders for every approval
> - **665** daily API usage series
> - **666** approval retry from CLI and MCP
> - **667** audit approved-action execution
> - **668** body-bound action approvals
> - **669** deployment approval end to end
> - **670** token expiry alerts for fleets
> - **671** webhook validation and test delivery
> - **672** dashboard fleet card
> - **673** CLI stops on a deployment awaiting approval
> - **674** audit client column and filter
> - **675** approval kind and application filters
> - **676** token updates
> - **677** usage bucket retention
> - **678** usage series and spike CSV exports
> - **679** notification delivery retention
> - **680** usage filters by application
> - **681** usage page application selector
> - **682** audit subscription client filters
> - **683** approval inbox kind links
> - **684** budget and spike alerts use the delivery log
> - **685** token and series MCP resources
> - **686** documentation refresh for the fleet features
> - **687** handoff deploy and state checks
> - **688** per-token IP allowlists
> - **689** fleet runbook and ADR implementation status
> - **690** per-organization webhook secrets
> - **691** audit MCP resource and review prompt
> - **692** approval inbox application filter
> - **693** full MCP approval loop acceptance
> - **694** architecture and threat model
> - **695** cross-application delivery inspection
> - **696** per-row decisions in the approval inbox
> - **697** generated interface reference
> - **698** environment and actor usage filters
> - **699** generated environment-variable index
> - **700** final agent deploy and state validation
> - **701** environments MCP resource and prompt
> - **702** fleet overview command
> - **703** generated changelog
> - **704** compaction handoff refresh
> - **705** usage page environment and actor selectors
> - **706** final live state audit
> - **707** release notes
> - **708** verification index
> - **709** client models and CLI command index
> - **710** final compaction handoff
> - **711** testing and verification guide
> - **712** cross-application deployment list
> - **713** final validation after the deployment list
> - **714** agent workflow cookbook
> - **715** glossary
> - **716** launch checklist
> - **717** final handoff refresh
> - **718** FAQ
> - **719** autonomy ladder guide
> - **720** security checklist
> - **721** retention and backup policy
> - **722** release-candidate CI and live checks
> - **723** upgrade guide
> - **724** troubleshooting guide
> - **725** final handoff state
> - **726** support matrix
> - **727** roadmap
> - **728** metrics and telemetry catalog
> - **729** final state
> - **730** decision log
> - **731** resume prompt
> - **732** pass summary
> - **733** pass close
> - **734** compaction preparation
> - **735** per-delivery retry dashboard view
> - **736** per-application approval webhooks
> - **737** Zot registry in the local-image install
> - **738** BuildKit in the local-image install
> - **739** Terraform application approval webhook fields
> - **740** Terraform `stratus_domain` resource
> - **741** Terraform application settings and import fix
> - **742** Terraform `stratus_token` resource
> - **743** Terraform `stratus_preview` resource
> - **744** Terraform environment variables and secrets
> - **745** Terraform `stratus_cluster` resource
> - **746** Terraform `stratus_organization` resource
> - **747** Terraform cluster/domain/preview data sources
> - **748** Terraform managed-resource data sources
> - **749** Terraform organization secret + cleanup
> - **750** Terraform token and organization data sources
> - **751** Terraform environment-secret data sources
> - **752** Terraform `stratus_reverb` resource
> - **753** Terraform deployment and doctor data sources
> - **754** verification index refresh
> - **755** ralph loop harness (`scripts/ralph.sh`)
> - **756** ralph wall-clock mode (`--for 1h`)
> - **757** ralph deadline lets running work finish
> - **758** admission-time image verification policy
> - **759** ralph prompt avoids tracked background jobs
> - **760** kubelet pids-limit preflight and k3s install guidance
> - **761** control-plane Postgres backup and restore
> - **762** control-plane Postgres connection saturation metrics and alert
> - **763** fleet load-test rehearsal and per-token concurrency fix
> - **764** per-cluster capacity plan and `scripts/capacity-plan.py`
> - **765** operations runbook rehearsals (`docs/36-operations-runbook.md`)
> - **766** organization webhook delivery retry
> - **767** break-glass admin recovery and sealing key rotation
> - **768** credential lifecycle audit coverage
> - **769** image digest pinning and upgrade-path docs
> - **770** secret scan, SBOM, manifest, checksums, and release bundle in chart/provider packaging
> - **771** v0.1 -> v0.2 upgrade rehearsal and rollback notes
> - **772** environment-level compute attribution (API/CSV/CLI/MCP/dashboard)
> - **773** versioned docs site and per-release changelog
> - **774** second-cluster disaster recovery drill with a real registry
> - **775** local release-candidate gate and verification index refresh
> - **776** ralph clean no-candidate exit (`NO_UNBLOCKED_CANDIDATES`)
> - **777** Laravel Rust 0.4 control-plane upgrade
> - **778** Siren Laravel Rust 0.4 upgrade (compiling stage)
> - **779** Siren Laravel Rust 0.4 live rollout (Zot restored, staging deployment 250)
> - **780** Laravel PHP runtime Phase 0 (`php-laravel.yaml`, runtime validation/detection/build-plan/doctor dispatch, CLI/MCP/OpenAPI)
> - **781** ralph sentinel false-positive fix + cache cleanup
> - **782** Laravel PHP runtime Phase 1 (PHP 8.5/8.6 base image matrix, Nginx/PHP-FPM/Composer/Node/extensions, local Zot/kind build path, `STRATUS_BUILD_BASE_IMAGE_PHP`)
> - **783** Laravel PHP runtime Phase 2 (PHP Dockerfile/build plan: Composer/npm commands, cache mounts, temporary non-secret `.env`, optional BuildKit secrets `composer_auth`/`npm_token`, runtime config-cache decision, env-filtered build plan, `COPY --chown` non-root fix, Dockerfile snapshots)
> - **784** Laravel PHP runtime Phase 3 (real `php-entrypoint`: runtime-only `.env` 0600, storage/bootstrap dirs, runtime `artisan optimize`, memory-based PHP-FPM workers, Nginx+PHP-FPM supervision/log forwarding, graceful SIGTERM drain, `STOPSIGNAL SIGTERM`)
> - **785** Laravel PHP runtime Phase 4 (`PHP_VERSION` 8.5/8.6 base-image selection + 422 guard, PHP `/up` probe defaults, managed/external/preview `DB_*`/`REDIS_*` resource aliases, migrate default verified)
> - **786** Laravel PHP runtime Phase 5 (committed fixture app, live git build + default migrate, `/up` probes, resource aliases in `.env`, config cache, forwarded logs, zero-downtime redeploy/rollback, scale-to-zero wake, gateway wake-race fix)
> - **787** Laravel PHP runtime Phase 6 (PHP `schedule:run` default + runtime-aware `schedule:list`/run, `queue:work --queue=<name>` default with explicit/Horizon override, worker pod env sizing/security/90s grace, fixture `schedule:run`/`queue:work`)
> - **788** Laravel PHP runtime Phase 7 (`PHP_RUNTIME=fpm|octane` toggle + 422 guard, `-octane-bookworm` FrankenPHP base variant/Dockerfile.octane/CI matrix/build script, entrypoint Octane start/supervision/drain, memory-derived workers + `OCTANE_WORKERS`/`LARAVEL_CLOUD_OCTANE_WORKERS` override, live fixture deploy/override/health/scale-to-zero wake)
> - **789** Laravel PHP runtime Phase 8 (PHP doctor rules for runtime/worker validation, prebuilt deploy command, lockfiles/PHP constraint/base extensions/Octane+Reverb packages via best-effort GitHub facts, queue/schedule guidance; effective `runtime` summary in doctor API + dashboard/CLI/MCP)
> - **790** Laravel PHP runtime Phase 9 (git-built fixture E2E: migrate/`/up`/aliases/logs, queue worker + one-off job, scheduler run/list, preview branch DB copy/refresh/drop/cleanup with isolated branch build, scale-to-zero wake; preview database branching resolves resource/env secret `DATABASE_URL`)
> - **791** Laravel PHP deploy-time `schedule:list` wake capture (one-shot capture Job + parsed UTC cron on Environment CR `scheduleWakeTimes`; operator wakes sleeping scale-to-zero envs at due cron, 15s requeue; doctor `onOneServer()` guidance; fixture `FIXTURE_SCHEDULE_CRON`/`FIXTURE_SCHEDULE_TASK`; live capture/redeploy/replace + sleeping-env wake verified)
> - **792** PHP wake-time observability (`schedule_wake_times` + `schedule_wake_count` in environment status API/OpenAPI/Rust client, dashboard Scaling and scheduler section, CLI `env-status`; live API/CLI/MCP/dashboard probe)
> - **793** next scheduled wake timestamp (domain `next_cron_occurrence`/`format_utc`, `schedule_next_wake_at` on environment status API/OpenAPI/Rust client, dashboard, CLI `env-status`; live API/CLI/MCP/dashboard probe)
> - **794** Laravel PHP fixture Reverb injection and gateway WebSocket routing (`php artisan reverb:start` runtime command, fixture `.env` `REVERB_*`/`VITE_REVERB_*`/`PUSHER_*` reporting, fixture Pusher WebSocket handshake; live deploy/attach/WS upgrade/detach verified)
> - **795** Laravel PHP fixture Reverb publish and gateway fan-out (concurrent fixture Pusher server: channel subscribe, ping/pong, `/apps/<id>/events` + `/batch_events` publish, event delivery; live 2-replica gateway fan-out publish/WS receive verified)
> - **796** Laravel PHP monorepo root-directory fixture (`root_directory` normalized in build-plan/Dockerfile `COPY`, GitHub detection honors configured root; committed monorepo fixture, live in-cluster build + default migrate deploy verified)
> - **797** Laravel PHP negative/doctor fixtures (committed `fixtures/negative/` manifests + doctor tests, explicit fix wording, live API/CLI/MCP blockers and repository-fact checks via local GitHub stub)
> - **798** Laravel PHP private Composer auth live proof (in-cluster build Job receives `composer_auth` from the environment `COMPOSER_AUTH` via a short-lived Secret and `buildctl --secret`; logs redacted; 401 without auth, authenticated build/deploy succeeded with private package in image and token absent from image/layers/logs)
> - **799** Laravel PHP private npm auth live proof (`npm_token` against the repo's effective registry via `.npmrc`, build-command failure masking fixed with `|| exit 1`, committed `fixtures/private-npm`, live 401 -> authenticated build/deploy with token absent from logs/layers/config)
> - **800** Laravel PHP stock Laravel 13 fixture (committed `fixtures/stock-laravel`, live in-cluster build/deploy with real Artisan migrate/`/up`/`/`/`/fixture`, database queue job, scheduler CronJob + captured wake, zero-downtime redeploy/rollback; operator defers the scheduler CronJob until the environment has a deployed image)
> - **801** Laravel PHP Octane fixture on stock Laravel (committed `laravel/octane` ^2.28 + `config/octane.php` + `frankenphp-worker.php` in `stock-laravel`, live `PHP_RUNTIME=octane` deploy with default 5/override 7 workers, 250/250 zero-downtime samples, scale-to-zero wake in 12.12s)
> - **802** Laravel PHP stock fixture preview acceptance (live PR branch DB copy/refresh/drop, preview `.env`, isolated branch build, host routing, cleanup; operator now inherits base environment secrets into derived preview secrets with rotation/removal sync)
> - **803** Laravel PHP Horizon fixture against external Valkey (worker deployment, job processing, failed-job API/CLI list + retry, queue autoscale 1->3->1; resource-secret env resolution and Laravel PHP Redis prefix/queue keys fixed)
> - **804** environment variable merge semantics (PUT `/variables` merges again; CLI `env-update --env` routes through it; PATCH `env` replace documented)
> - **805** Laravel PHP Horizon against bundled managed Cache (operator `<cache>-env` REDIS_URL/REDIS_* aliases, failed-job retry FQDN pod host, live worker/job/retry/depth/autoscale on managed Valkey)
> - **806** queue depth/purge/autoscale prefer the environment's REDIS_URL (attached resource secret) over `STRATUS_QUEUE_REDIS_URL` and run `redis-cli` in the matching Redis/cache pod, so managed caches work without a port-forward
> - **807** regenerate the committed Rust client for `BuildPlan.root_directory` and restore `make ci` parity (fmt drift in control plane/operator)
> - **808** PHP 8.6 stock Laravel fixture live on 8.6.0 + promote 8.6 to default (8.6 FPM/Octane Dockerfiles build phpredis 6.4.0RC3 from source + mbstring fallback; Zot 8.6 tags; deploy 352 succeeded with `/up`/`/fixture`/migrate/scheduler; stale `ProgressDeadlineExceeded` retry fix)
> - **809** Octane/FrankenPHP fixture live on PHP 8.6 default (stock-laravel deployment 353 on `stratus/php:8.6-octane-bookworm`; PHP 8.6.0 ZTS, `workers=5 (memory 512MB)`, `/up` HTTP+HTTPS 200, `/fixture` db_ok/migrations 4, 12s scale-to-zero wake)
> - **810** dev gateway image rebuilt with the loop-786 `waking` fix and rolled into kind; 5s scale-to-zero wake proven on PHP 8.6 Octane (12.17s) and FPM (13.17s) stock fixtures
> - **811** doctor prebuilt deploy-command provenance: image provenance resolved from the matching deployment digest (git-built images no longer warn; runtime summary shows the effective default deploy command); live git-built deploy verified, prebuilt warning still fires
> - **812** PHP build plan gates Node steps on `package.json` so Composer-only Laravel apps build; live `fixtures/laravel-app` deploy plus stock-Laravel npm/Vite regression verified
> - **813** PHP Node steps script/lockfile-aware (`npm ci` only with `package-lock.json`, `npm run build` only with `scripts.build`); committed `fixtures/node-no-lock`, live Composer-only/lockfile-less/stock Node deploys verified
> - **814** PHP missing-`APP_KEY` deploy preflight (shared doctor fix message; `php-laravel` deploy returns 422 before enqueueing when applied env and the environment Secret lack `APP_KEY`; live throwaway envs verified and cleaned up)
> - **815** PHP `APP_KEY` from `envFrom` secrets and pending changes (organization + attached-resource `<resource>-env` keys, effective pending env in doctor and deploy preflight; live org/resource/pending add-and-remove probes verified)
> - **816** PHP runtime docs surfaces refresh (docs/30 support matrix, docs/31 roadmap, docs/18 release notes, docs/37 phase table for loops 808-815; docs site check)
> - **817** PHP 8.5 stock Laravel fixture regression after 8.6 default promotion (deployment 364, PHP 8.5.13, `/up` + `/fixture` live, cleanup)
> - **818** interface reference regeneration (docs/16 363 operations + GET /deployments, 264 components, 14 static + 14 templated resources; docs/17 total, docs/19 index)
> - **819** PHP 8.5 Octane stock Laravel fixture regression after 8.6 default promotion (deployment 365, PHP 8.5.13 ZTS, Octane 5 workers, `/up`/`/fixture` live, cleanup; 8.5/8.6 FPM/Octane matrix complete)
> - **820** PHP doctor `laravel/reverb` repository-fact live proof via local GitHub stub (Reverb attached by API, `reverb_package_missing` only on the repo without `laravel/reverb`, API/CLI/MCP match, cleanup)
> - **821** PHP fixture custom domain with local-CA TLS and HTTPS routing (cert-manager `stratus-ca`, SAN/CA verified; domain-delete and app-delete certificate Secret cleanup fixed live)
> - **822** PHP fixture custom-domain `forceHttps` redirect through the gateway (HTTP 308 to `https://loop822.php.test/...`, `X-Forwarded-Proto: https` and HTTPS 200 with local-CA `stratus-ca`, toggle off restores HTTP 200, cleanup)
> - **823** gateway `www.`→apex plus `forceHttps` single-hop redirect fix (`www.example.test` plain HTTP redirects straight to `https://example.test/...` when the apex forces HTTPS; global `GATEWAY_REDIRECT_HTTPS` too; gateway image rebuilt/imported/rolled, live custom-domain probe with local-CA TLS, cleanup)
> - **824** full `make ci` parity with SSD target (all checks passed, no source drift; domain 64, control plane 372, operator 36, gateway 49, client 5, secrets 10, provider, docs-site 53/54; live API/staging 200, cleanup)
> - **825** HTTPS `www.<apex>` custom-domain certificates (apex cert SANs include `www.<apex>` for local CA + cert-manager; gateway SNI resolves `www.<apex>` to the apex cert; control plane 373, gateway 50; live throwaway app cert SAN/CA verified and HTTPS www 308→apex 200 in one redirect, cleanup)
> - **826** repository made public (Apache-2.0) + GHCR image publishing (registry decision: `ghcr.io/flakolefluk/stratus/*`; Images workflow logs in and pushes multi-arch control-plane/operator/gateway/wake-proxy + Rust/PHP base images; CI/Images green)
> - **827** keyless cosign signing/verification in Images + chart OCI publishing to GHCR (images and chart signed by digest with GitHub OIDC, verified with exact workflow identity; chart job uploads release artifacts; local Zot publish + real cosign sign/verify + script tests)
- **828** published GHCR install rehearsal (`make ghcr-rehearsal` script + offline test, signed OCI chart keyless verified and installed pinned by digest on kind, all four image digests pinned, health/gateway/operator/wake-proxy smoke checks, cleanup; signed chart/wake-proxy/rust/php-8.5-fpm verified keyless)
- **829** CycloneDX SBOM attestations (`scripts/cosign-release.sh attest-sbom`/`verify-sbom`, Images workflow attests+verifies SBOM for every published image and the OCI chart keyless, local Zot live attest/verify/negative checks, docs)
- **830** milestone push of 828/829 + published GHCR verification (CI 50296267864 and chart-only Images 50296267692 green; keyless `verify-sbom` on GHCR chart `sha256:9d661011…` decoded CycloneDX 1.5/789 components; keyless signatures verified for operator `33974906…`, gateway `0260e33d…`, wake-proxy `d11cecac…`; control-plane multi-arch still building so install rehearsal waits)
- **831** pre-release publishing uses immutable full-SHA tags on `main` and unique `<chart>-dev.g<sha>` chart prereleases (version tags reserved for releases; legacy tags remain)
- **832** publishing and release procedure documented in `docs/38-releasing-and-publishing.md`
- **833** tag-triggered release workflow (`.github/workflows/release.yml`, `scripts/verify-release-tag.py`, `scripts/assemble-release.sh`, digest-pinned `release-manifest.json`, keyless tag identity, ref-independent publish concurrency, offline tests + stubbed end-to-end assembly; no `v*` tag pushed yet)
- **834** local release dry run (`make release-dry-run` / `scripts/release-dry-run.sh`, `scripts/stub-oci-image.py`, `scripts/test-release-dry-run.py`): tag validation, chart publish at explicit `X.Y.Z` into throwaway local Zot repo, stubbed runtime/base manifests, local-key sign/attest, `assemble-release.sh`, manifest/checksum/bundle validation, cleanup; live verified against local Zot, no service restart
- **835** full `make ci` parity with the SSD target (`STRATUS_CI_SKIP_DISK_CHECK=1 STRATUS_CI_TARGET=/Volumes/PortableSSD/stratus-ci-target make ci`): all checks passed including the new release dry-run shell/Python checks, no source drift, live stack unchanged
- **836** offline release-artifact verifier (`scripts/verify-release.py` + 9-test `scripts/test-verify-release.py`): validates `release-manifest.json` digest pins/refs/SBOM/secret-scan metadata, exact `SHA256SUMS` set, and bundle members (rejects extra/missing/traversal/symlink/renamed); wired into `release-dry-run.sh` and CI, docs updated, live dry run against local Zot passed
- **837** release workflow verifies the assembled bundle before publish (`release.yml` runs `verify-release.py dist/release --expect-version/--expect-tag/--expect-commit` before upload + `gh release create`; `test-release-publishing.py` asserts the step/order and runs the verifier on the stubbed assembly directory and tarball; full SSD `make ci` passed)
- **838** verification index refresh (loops 831-837 indexed in `docs/19` with current `docs/07` headings/offsets; retitled loop 831 heading, added the docs-only loop 832 publishing/release procedure record, indexed 835-837; `make docs-check` passed)
- **839** GitHub Actions pinned to full commit SHAs (58 remote `uses:` refs across 10 actions in 4 workflows with version comments; `scripts/check-action-pins.py` in `make ci`/CI; workflow pin snapshot + failure fixtures in `test-release-publishing.py`; docs 38/23/20; offline yaml/shell/py/docs checks passed, no service restart)
- **840** dependency/image vulnerability scanning gate (`scripts/vulnerability-policy.json`, `scripts/vuln-gate.py`, offline `scripts/test-vuln-gate.py`; Trivy scans repo dependencies in CI and every pushed runtime/base image digest in Images/Release, policy gate fails on CRITICAL or fixable HIGH with <=90-day justified exceptions and fail-closed malformed input; docs 20/23/38; action pins now 64 refs/11 actions; no service restart)
- **841** legacy GHCR tag cleanup tooling (`scripts/ghcr-legacy-cleanup.py` plan/apply with base-image/release/`main`/full-SHA protection, `ghcr-cleanup.yml` guarded workflow_dispatch, offline fake-API `scripts/test-ghcr-cleanup.py`; docs 20/23/38/07/19; action pins 65 refs/11 actions/6 files; actual deletion owner-bound; no service restart)
- **842** Images `workflow_dispatch` image selection and `force_all` inputs (empty dispatch diffs HEAD commit instead of rebuilding all, explicit selectors fail closed, workflow selection logic executed against temp git repos in `test-release-publishing.py`; docs 38/20/23/18/07/19 updated; no workflow dispatched, no service restart)
- **843** base-image digest pinning from release manifests (`STRATUS_BASE_IMAGE_MANIFEST`; runtime specs declare `base_image_manifest_key`; control plane parses `release.base_images` fail-closed, pins Rust/PHP `FROM ...@sha256:...` unless explicit registry override wins; build-plan API exposes `base_image`; deploy preflight rejects bad manifests with 422; live kind API/cleanup verified)
- **844** external application-registry mode hardening: build Job push credentials via `DOCKER_CONFIG` (`config.json` Secret), registry CA/insecure buildkitd config for push + base-image hosts, automatic `stratus-registry-pull` dockerconfigjson Secret attached to deployed environment specs/pods/command Jobs, chart `registry.credentials`/`apiUrl`/`insecure`/`caCert` wiring, k3s installer `STRATUS_REGISTRY_MODE=external`/`STRATUS_BUILDKIT_*` flags, build-plan uses configured registry, chart/installer tests; live Job manifest + auth Secret verified, full authenticated push/pull deploy pending (kind node disk exhaustion/OrbStack stop during probe)

> - **848** agent-first fresh-install acceptance: chart-managed `stratus/mcp`
>   Deployment/Service at console ingress `/mcp` with `STRATUS_MCP_URL` and
>   `STRATUS_TRUSTED_HOSTS` service-DNS trust (app env override), MCP added to
>   Images/Release/assemble/dry-run/verifier/GHCR cleanup/k3s installer/chart
>   checks, `apps/mcp/Dockerfile`; docs/13 limits refreshed. Live kind packaged
>   MCP pod served initialize (200), 291-tool admin catalog, `list_applications`
>   tool call, bearer 401, GET /mcp 405, /healthz 200; end-to-end agent probes:
>   client pin 403/200, destructive 202 approval_required → agent decide 403
>   `agent_cannot_decide` → human decide/reject 200 → MCP `_approval` retry
>   consumed once and deleted app, agent token creation forced `actor=agent`,
>   read scope 403 `insufficient_scope`, budget 200→429 `budget_exhausted`,
>   usage attribution row present; cleanup removed namespace/apps/approvals/
>   tokens, restored original launcher, 6 pods, 0 Jobs, health 401/200,
>   staging HTTP+HTTPS 200, disk ~3.8 GiB free `/`. Next candidate: none
>   unblocked — remaining items are owner/environment-bound (first `v0.1.0`
>   tag push / legacy GHCR cleanup, real-host install, multi-node/HA, public
>   ACME/DNS, shared Reverb presence).
> - **845** authenticated external-registry push/pull deploy proof (pull-secret `string_data` + Environment CR `imagePullSecrets` string-list fixes, live authenticated Zot build/push, generated pull secret, `/up` + `/fixture` via gateway, kind node containerd snapshot repair)
>
> Remaining v1.0: a real host and multi-node HA (keyless cosign shipped loop 827).
>
> The agent-first interface is live for **external** agents and has grown into
> a fleet surface: remote MCP with profiles, effect annotations, scopes,
> token/org budgets, per-token rate limits, client and IP pins, rotation
> overlap, body-bound one-shot approvals (human-only decisions, signed links,
> bulk/per-row inbox, reminders), usage attribution with daily series, spikes,
> cost, CSV, environment/actor/application filters, retrying signed webhooks
> for approvals/budgets/spikes/expiry, an org webhook secret, fleet/token/audit
> MCP resources and prompts, `stratus fleet`, and retention jobs. The dashboard
> presentation is complete (usage environment/actor filters in loop 705,
> cross-application delivery inspection and retry in loop 735, per-application
> approval webhook overrides in loop 736); remaining work is non-agent v1.0
> work.
>
> Reverb/preview injected URLs still point at the local gateway; a real cloud
> metadata endpoint is needed to close the CIDR-exception check.

### Latest loops (2026-12-20)

- **849** native amd64/arm64 builds and GHCR registry cache shipped in
  `efdb0d1` and validated live: dispatch `50639958892` green in 11m (native
  amd64/arm64 builds for control-plane, gateway, php:8.5-octane; per-arch
  digests merged with `docker buildx imagetools create`; keyless signed,
  SBOM-attested, Trivy-scanned and gate-passed); GHCR multi-arch indexes and
  `buildcache-*` tags confirmed; push CI `50639927176` green.
- **850** legacy GHCR cleanup follow-up applied: plan `50648771140` proposed 3
  versions (143 kept); apply `50648866148` deleted
  `control-plane`/`operator`/`gateway` versions tagged `sha-9fa66d7, 0.1.0`.
  `wake-proxy:0.1.0` shares its digest with `main`, so protection keeps that
  version; base images untouched.
- **851** Debian trixie base images + exception pruning: all Dockerfiles,
  published base tags (`rust:1.100-trixie`,
  `php:{8.5,8.6}-{fpm,octane}-trixie`), runtime specs, release scripts,
  chart/install docs, and tests moved bookworm→trixie. Local trixie builds and
  Trivy scans passed (PHP 8.6 FPM, PHP 8.5 Octane, Rust base, runtime base);
  four exceptions removed (`zlib1g`, `zlib1g-dev`, `libsqlite3-0`, `libaom3`),
  policy now **24** exceptions (22 npm-bundled tar@7.5.22 + trixie-unfixed
  `libxml2`/`linux-libc-dev`), all expiring 2027-03-18. Offline tests pass:
  `vuln-gate --check-policy`, `test-vuln-gate`, `test-php-image`,
  `test-release-publishing`, `test-release-dry-run`, `test-verify-release`,
  `test-secret-scan`, `test-ghcr-cleanup`, `check-action-pins`, YAML parse,
  `cargo fmt --check`, domain 64, control-plane 383. Push `Images` run
  `50651302715` green (29/29 jobs): `rust:1.100-trixie`, all four
  `php:{8.5,8.6}-{fpm,octane}-trixie` tags, and all five runtime images built
  natively, signed/attested, scanned and published; gate results
  control-plane/gateway/operator/mcp suppressed=0, rust=23, php=24 (per policy).
  Push CI `50651302758` failed only on control-plane `cargo fmt --check`;
  formatted in the follow-up commit. Local kind stack restored:
  port-forwards, rebuilt control plane/operator, `/up` 200, `/api/health` 200,
  staging HTTP/HTTPS 200; pre-existing `smoke` fixture pod is
  `ImagePullBackOff` (`smoke:local` absent from node after restart).
- **852** superseded bookworm GHCR base/buildcache tags retired: extended
  `ghcr-legacy-cleanup.py` with `plan-base`/`apply-base` (allowlist-only;
  trixie/shared-buildcache/signature/unknown tags protected) and target choice
  in `ghcr-cleanup.yml` + offline tests. Plan `50687141265` (7 delete, 206
  kept), apply `50687218413` deleted `rust:1.100-bookworm`, the four PHP
  `*-bookworm` base tags, and the two `buildcache-*-bookworm-*` tags across
  `stratus/rust`/`stratus/php`; GHCR now holds only trixie base tags, shared
  buildcache tags, and signatures/attestations (9 rust, 30 php).
- **853** local dev aligned to trixie: pushed all trixie base tags to local
  Zot 5050, updated `/tmp/start-cp-keyfile.sh` overrides to
  `rust:1.100-trixie`/`php:8.6-fpm-trixie`, restarted control plane and
  verified Siren build-plan `base_image=.../stratus/rust:1.100-trixie`. Repaired
  `default/smoke` fixture (`smoke:local` scratch Go `/up` server as uid 65532
  loaded into kind); all 6 default pods Running. Refreshed `docs/10` to a
  loop-853 status-verified inventory and updated docs 07/08/19/20/23/38.

- **854** fresh Ubuntu 24.04 VM cold-install rehearsal (Lima/k3s/published GHCR
  digests) and fresh-host fixes: installer CNPG `--server-side
  --force-conflicts`, cert-manager v1.17.1 alignment, installer rollout waits
  instead of Helm `--wait` (first-consumer build-cache PVC would hang),
  BuildKit `appArmorProfile: Unconfined`, console ingress issuer selection
  (self-signed Issuer default, ACME/existing issuer), gateway Service
  `ClusterIP` + Traefik `IngressRoute` HTTP catch-all / `IngressRouteTCP` TLS
  passthrough, installer gateway TLS enabled with `<release>-console-tls`.
  Fresh install completed in 41s: 0 preflight warnings, 8/8 pods Running,
  console Certificate Ready, console HTTPS `/up` 200, `/api/health` ok, login
  302, unknown HTTP/HTTPS hosts routed to gateway, `/mcp` 401, `llms.txt` 200.
  `chart-check.sh` and `test-k3s-installer.sh` updated and passing. Local VM
  deleted after verification; real host/public DNS/ACME/Siren acceptance still
  requires a cloud VPS.
- **855** real-host cold install on Hetzner CX23 (`stratus-acceptance`,
  `fsn1`, IPv4 `49.12.105.22`, Ubuntu 24.04.5, 2 vCPU/4 GB/40 GB, backups off,
  firewall 22 from owner IP + 80/443 public): provisioned with `hcloud` from
  `~/.config/stratus/hetzner-token`; installed k3s v1.37.4, Helm 3.22.2, repo
  `fb3c621`, ran `deploy/install/k3s.sh` with pinned GHCR `main` digests in
  **82s** (preflight 0 warnings, 8/8 pods Running). Public wildcard DNS via
  `apps.49-12-105-22.sslip.io`; enabled ACME HTTP-01 (`stratus-acme`) and
  **Let's Encrypt** console certificate Ready in 50s. Public no-`-k` checks:
  `/up` 200 (ssl_verify=0), `/api/health` ok, `/login` 200, login POST 302 →
  dashboard 200, `/mcp` 401. Password on host at
  `/root/stratus-acceptance-password`; values at `/root/stratus-values.yaml`;
  SSH key `~/.ssh/stratus_hetzner`. Private Siren repo connected via
  fine-grained PAT; org `stratus-acceptance`, app `siren`, environment
  `production` created; first Siren build compiled in 17m02s on 2 vCPU but
  exposed/fixed three more fresh-host bugs: build-cache PVC must be in tenant
  namespace, bundled registry/BuildKit addresses must be namespace-qualified,
  and containerd needs an HTTP mirror for bundled Zot (installer writes
  `registries.yaml`). Deployment 2 built image `siren:manual-2`
  (`sha256:4e8b7508…`); retry deployment 3 succeeded with the prebuilt image;
  HTTPS `/up` 200 (Let's Encrypt cert for `production.apps...` after copying
  `stratus-gateway-certificates` from `default` to `stratus-system`, rolling
  the gateway, and issuing via `POST /api/routes/{host}/issue`); retry
  deployment 4 applied staged `APP_ENV/APP_DEBUG/APP_URL` and `/api/version`
  200. `/siren` is currently 500 because Siren has no Postgres/Valkey/Reverb
  attached (`127.0.0.1:5432 refused`). Remaining acceptance: attach managed
  resources, configure `QUEUE_CONNECTION=redis`/`CACHE_STORE=redis`/
  `SESSION_DRIVER=database`/`BROADCAST_CONNECTION=reverb`/`SEARCH_ENGINE=database`,
  verify `/siren`, preview/backup-restore/agent approval/webhooks, then
  optionally switch from sslip.io to owner domain.
### Real-host Siren deploy follow-ups (2026-12-21, loop 855)

Active host: Hetzner CX23 `49.12.105.22`, console
`https://console.apps.49-12-105-22.sslip.io`, org `stratus-acceptance`,
app `siren`, environment `production` (`production.apps.49-12-105-22.sslip.io`).
Private repo connected via fine-grained PAT; `APP_KEY` patched into the
environment secret (doctor 0 blockers / 2 info); deployment 1 cancelled after
build push failed on short registry hostname; deployment 2 rebuilding with the
fixed FQDN. Task list to finish/fix:

1. **Auto-generate `APP_KEY`** per environment (Laravel Rust/PHP); docs/05 says
   platform injects it, current behavior only doctor-blocks.
2. **Startup reconciliation for in-flight deployments:** deployment 1 stayed
   `building` after control-plane restart + failed build Job; needs reconcile
   or automatic fail instead of manual cancel.
3. **No placeholder workload before first deploy:** environment creation
   produced `stratus/siren:main` `ImagePullBackOff` pod; wait for a real image
   or mark pending.
4. **BuildKit cache reuse:** second Siren build recompiled all crates (~17m);
   verify build-cache PVC path / add sccache; document 8 GB recommended for
   Rust builds (4 GB CX23 needed 2 GiB swap).
5. **UI:** Deployments button added on Applications environment rows
   (`Applications/Show.tsx`), needs next control-plane image rollout to appear
   on the live host (environment page already links Deployments). **Build
   logs are blank while building:** logs are only stored after the build Job
   finishes; `/api/deployments/{id}/logs` returns 404 during the build. Add
   live log streaming/Job-log fallback + explicit in-progress empty state.
6. **Gateway/cert namespace bug:** `certificates.rs` writes cert-manager
   Certificate + gateway SNI secret in tenant `default`; gateway lives in
   `stratus-system`. Add `STRATUS_GATEWAY_NAMESPACE` (chart sets release
   namespace) for certificate/secret/roll operations; live workaround copied
   `stratus-gateway-certificates` and rolled gateway.
7. **Auto-issue default environment host cert** on first deploy/route (route
   was `tls.state=missing` until manual `POST /api/routes/{host}/issue`).
8. **Inject `APP_URL`/production defaults** per environment (Laravel Rust
   TrustHosts returned 400 until `APP_URL` was staged manually; `APP_ENV`,
   `APP_DEBUG` also needed).
9. **Clean stale failed placeholder ReplicaSets/pods** (`production-5d…`,
   `production-f5…` remain `ErrImagePull` after successful rollouts).
10. **Finish acceptance:** attach managed Postgres (pgvector)/Valkey/queue/
    Reverb, set `QUEUE_CONNECTION=redis`, `CACHE_STORE=redis`,
    `SESSION_DRIVER=database`, `BROADCAST_CONNECTION=reverb`,
    `SEARCH_ENGINE=database`, verify `/siren`, preview, backup/restore, agent
    MCP approval/usage/webhook; then record in docs/07, tick docs/23, and
    optionally switch from `sslip.io`/placeholder ACME email to owner domain.
7. **Committed chart/installer fixes in this push:** build-cache PVC tenant
   namespace, namespace-qualified registry/BuildKit FQDNs, installer
   `registries.yaml` HTTP mirror, chart-check/test-k3s coverage, docs 07/08/12.

### State at this handoff

- **Compaction checkpoint:** the loop-754 pass stopped at **791,300 / 1,000,000**
  tokens. Loops 755-756 added `scripts/ralph.sh`, which runs one fresh session
  per loop (and supports `--for 1h` wall-clock runs) and keeps each iteration
  small, so the 750k stop line only applies to
  long single-session passes. Compact before resuming; for unattended work use
  the harness instead of one growing session.
- **Context:** fresh session after the loop-734 compaction; loops 735-754
  ended at the **75% context stop line**. **No in-flight work**, tree clean
  and pushed after the loop-754 commit. Stop here and compact before starting
  another loop; re-read this file
  and `docs/09`, run the restart recipe and live checks, then pick a next
  candidate below. The 75% stop line is **750,000 tokens**: do not start
  another loop at or above it; record any in-flight state here and compact.
- **Product guardrail (loop 637):** Stratus does **not** embed or run its own
  LLM agent. It is the substrate for **external** agents (coding agents, chat
  agents, CI) acting with scoped tokens. Do not build a Stratus-owned deploy
  doctor, incident agent, or background reasoner.
- **Agent-first status (loops 634-733):** the full fleet surface is shipped
  and verified — tokens/actors/scopes, token/org budgets, rate limits, client
  and IP pins, rotation overlap, token updates, body-bound approvals with
  human-only decisions and signed links, bulk/per-row inbox, reminders, usage
  attribution/series/spikes/cost/CSV with environment/actor/application
  filters, dashboard fleet card/selectors, retrying signed webhooks with
  per-org secrets and delivery inspection, MCP profiles/resources/prompts,
  `stratus fleet`, retention jobs, and the docs 13/14/15/16/17/20/21/22/25/26/
  27/28/29/30/31/32/33/34 set.
- **CI:** Repository is public (`github.com/flakolefluk/stratus`, Apache-2.0)
  since loop 826, so GitHub Actions runs on the free public tier. `CI` and
  `Images` workflow results are recorded on `main`; `make ci` and `make doctor`
  remain the local release gate (both passed loop 807/824, and `make ci` local
  passed loop 826 after the GHCR switch). The Images workflow publishes
  `ghcr.io/flakolefluk/stratus/*` on pushes to `main`. Loop 830 pushed
  828/829 (`ef908e9`); CI **50296267864** and chart-only Images
  **50296267692** passed, keyless `verify-sbom` verified the published chart
  `sha256:9d661011…` (CycloneDX 1.5, 789 components), and keyless signatures
  verified for operator `33974906…`, gateway `0260e33d…`, and wake-proxy
  `d11cecac…`. Images run **50289338178**'s control-plane multi-arch job
  (started 11:50Z) was still building at loop close, so the signed
  `0.1.0` control-plane digest and the default-verified rehearsal await it.
- **Live dev environment:** kind `stratus` (v1.32.2), one operator process, one
  control plane (control plane restarted detached at loop 844 with the
  external-registry hardening binary, then restored to the original
  `/tmp/start-cp-keyfile.sh` launcher; kind node restarted and
  `moby/buildkit:rootless` reloaded after the probe's disk exhaustion;
  port-forwards restarted; `/tmp/start-cp-keyfile.sh` overrides intact;
  rebuilt via watchdog on the SSD warm target and copied to `/tmp`; same
  `/tmp/stratus-key`; loop 825 apex
  `www.` certificate SAN issuance source, rebuilt via watchdog on the SSD
  warm target and copied to `/tmp`; same `/tmp/start-cp-keyfile.sh` and
  `/tmp/stratus-key`; loop 825 HTTPS `www.<apex>` certificate probe (gateway
  image rebuilt/imported/rolled, manifest digest `sha256:d35d3292…`, includes
  the `www.<apex>` SNI apex-cert fallback; port-forwards restarted); loop 823
  custom-domain `www.`→apex + `forceHttps` single-hop redirect probe (previous
  gateway image digest `sha256:32e3de03…`, no control-plane restart;
  port-forwards restarted); loop 822 custom-domain
  `forceHttps` redirect probe (no rebuild/restart; gateway rolled by cert
  issue/delete and port-forwards restarted); loop 820
  GitHub-stub probe; loop 819 PHP 8.5 Octane
  base-image probe; loop 817
  PHP 8.5 FPM base-image regression; loop 815 PHP `APP_KEY` org/resource
  `envFrom` + pending checks; loop 814 PHP missing-`APP_KEY`
  deploy preflight; loop 813 script/lockfile-aware PHP Node steps; loop 812
  Composer-only PHP npm gate; loop 811 doctor image provenance; loop 810 temporary Octane
  base-image override for the wake proof then restored to the FPM override;
  loop 806 managed-cache queue Redis env precedence + pod exec; loop 805
  failed-job pod-host FQDN matching; earlier restarts loop 804/803/801/799);
  gateway image
  rebuilt/imported/rolled at loop 825 (`gateway:linux`, manifest digest
  `sha256:d35d3292…`, built in Docker from the Zot rust builder, includes the
  `www.<apex>` SNI apex-certificate fallback; the prior loop 823 image
  `sha256:32e3de03…` had the `www.`→apex + `forceHttps` redirect fix, and the
  loop 810 binary sha256 `972a4f0c…` had the loop-786 `waking` fix); operator rebuilt and
  restarted detached at loop 800 with `/tmp/stratus-key` (scheduler CronJob
  waits for a deployed image), rebuilt/restarted at loop 802 (preview secrets);
  MCP restarted loop 792); 6 pods (`smoke`,
  `staging`, `staging-reverb`, gateway, postgres, valkey), 0 Jobs;
  health/staging HTTP+HTTPS all **200**; staging runs deployment 250 (`host.docker.internal:5050/siren:manual-250`, digest
  `sha256:ae1055d3ce7b2d03f279813a6ae3b15c4f6b04d56f3145db230515bafebb29af`,
  laravel-rust 0.4.0, `/api/version` `{"laravel":"0.4.0"}`); staging-reverb
  stays on `host.docker.internal:5050/siren:manual-180`; production is scaled
  to 0; no managed databases or caches; cluster registry empty; only `siren` installed
  (all probes and approvals cleaned); Zot container `stratus-zot` is running
  on `127.0.0.1:5050` with a fresh SSD registry tree
  (`/Volumes/PortableSSD/stratus-zot/registry`) and serves `siren`
  (`manual-180`, `manual-250`), `stratus/rust` (`1.100-bookworm`), and
  `stratus/php` (`8.5-fpm-bookworm`, `8.5-octane-bookworm`,
  `8.6-fpm-bookworm`, `8.6-octane-bookworm`); cert-manager v1.21.3
  with the `stratus-ca` issuer; disk **~3.7 GiB free** on `/` at loop 825
  (release target lives on the SSD `/Volumes/PortableSSD/stratus-release-target`;
  control plane/operator rebuilt there and copied to `/tmp`); control plane
  restarted at loop 825 (apex `www.` certificate SAN issuance source; gateway
  rolled by cert issue/delete and port-forwards restarted), loop 821
  (custom-domain TLS cleanup fixes; gateway rolled by cert issue/delete and
  port-forwards restarted), loop 822 (custom-domain
  `forceHttps` probe; gateway rolled by cert issue/delete and port-forwards
  restarted, no control-plane restart), loop 820 (GitHub-stub
  doctor probe, restored to 8.6 FPM launcher), loop 819 (8.5 Octane fixture
  probe, then restored to 8.6 FPM
  override), loop 814 (PHP missing-`APP_KEY` deploy preflight), 813
  (script/lockfile-aware PHP Node steps), loop 812
  (Composer-only PHP npm gate), loop 811 (doctor image provenance), loop 810 (temporary Octane base-image override for the short-timeout
  wake proof, then restored to the FPM override), loop 808 (PHP 8.6
  default + stale rollout-condition retry fix),
  loop 806 (queue Redis env precedence + cache-pod exec), loop
  805 (managed-cache failed-job retry pod host; shuffled from
  loop 804/803), loop 799 (private npm build
  secrets + dynamic registry npmrc +
  build failure guard; loop 798 private Composer build secrets; loop 797
  negative doctor fixtures + fix wording; loop 796 monorepo
  `root_directory` support + root-aware GitHub detection,
  `STRATUS_BUILD_BASE_IMAGE_PHP` still set in
  `/tmp/start-cp-keyfile.sh`), CLI rebuilt at loop 793 (MCP rebuilt at loop
  792: 291 MCP tools,
  `ship`/`app-update --runtime`, runtime summary in doctor, `env-status`
  scheduled wakes/next wake); operator
  rebuilt at loop 800 with the same `/tmp/stratus-key` (mode 0600; the loop-767
  rotation rehearsal ended restored to the original K0 key and no previous
  key); kubectl context
  `kind-stratus`. Loop 845 rebuilt/restarted the control plane (pull-secret and CR
  `imagePullSecrets` fixes), verified authenticated external-registry
  build/push/pull against a throwaway authenticated Zot on 5051 (app
  `loop845-ext`, deployment 413, `/up` + `/fixture` 200 through the gateway),
  then stopped that Zot/git daemon and restored the original
  `/tmp/start-cp-keyfile.sh` launcher. Kind node containerd snapshot dirs
  `6268`–`6271` were restored from content blobs with xattrs/capabilities
  (`newuidmap`/`newgidmap`) and `moby/buildkit:rootless` re-imported; 6 default
  pods, 0 Jobs, apps `[siren]`, Zot 5050 catalog `[siren, stratus/buildkit,
  stratus/php, stratus/rust]`, host `/` **~5.5 GiB free**, node `/var` **~4.9
  GiB free**. Failure/recovery procedures live in
  `docs/36-operations-runbook.md`. Migrations through `2027_03_19` are applied (`actor`,
  token `budget`, `approvals` + `consumed_at`, token `require_approval`, org
  `api_request_budget`, `last_used_client`, `previous_token_hash`,
  `api_usage_records` unique bucket, `allowed_clients`, token
  `rate_limit_per_minute`, org `api_requests_alerted_at`, audit `client`,
  audit-subscription `clients`, token `allowed_ips`, org `webhook_secret`,
  usage `environment_id`, application `approval_webhook_url` and sealed
  `approval_webhook_secret`). Production is scale-to-zero at 0 and keeps the
  old `siren:linux` image in the kind node for wake. Docker images and old
  probe images were pruned to recover disk; rebuild local images with
  `make install-local` if needed, and `moby/buildkit:rootless` is loaded in
  Docker for the next on-demand BuildKit start (the container was removed
  after loop 779's build). The CNPG operator and its
  images are removed after loop 633; the local install harness re-installs
  them on demand. A remote MCP server is running on `127.0.0.1:8081`
  (`/tmp/stratus-mcp --http`); restart it with
  `STRATUS_API_URL=http://127.0.0.1:8000 /tmp/stratus-mcp --http 127.0.0.1:8081`.
  `make preflight` on the dev kind node warns that `podPidsLimit=-1`
  (unlimited); the k3s install path caps it at 512 (loop 760).
- **Local install:** Linux release binaries for the four images are in
  `/Volumes/PortableSSD/stratus-linux-bin`; `make install-local` uses them to
  build `stratus/*:local` and install a second release. Rebuild them in a
  `rust:1.100-trixie` container if missing.
- **CI disk note:** `make ci` refuses to run under ~4 GB free. When the target
  is on the SSD and host space is low, use
  `STRATUS_CI_SKIP_DISK_CHECK=1 STRATUS_CI_TARGET=/Volumes/PortableSSD/stratus-ci-target make ci`;
  `docker image prune -a -f` frees VM space (the host file shrinks later).
- **Tooling:** `kind` v0.33.0 is installed in `~/.local/bin` (a real second
  cluster is now easy); Helm is available. A second cluster needs its own
  operator process with that cluster's kubeconfig and the shared sealing key.
- **Tests:** domain **66**, **407** control-plane + 36 operator, **5** generated Rust client,
  gateway 50 (33 lib + 17 bin), Siren 93, secrets 10, 9 Go provider unit tests + 2 acceptance, php-image 1,
  release-publishing 1, release verifier 9, ghcr cleanup 1, 291 MCP tools, CLI 6, fleet rehearsal 2, secret-scan/release-artifacts 7,
  docs-site 5; Rust client 243 models / 362 methods; 363 REST
  operations, 256 schemas (264 OpenAPI component definitions), 307 CLI
  commands, 14 static + 14 templated MCP resources, 11 prompts.
- **Dev-stack rule:** the control plane uses the ambient kubeconfig for
  "local" calls. Keep `kubectl config use-context kind-stratus` current (or pin
  `KUBECONFIG`) before starting it, and after deleting a test cluster.
- **Disk rule:** Siren unpacks to ~3 GB inside a kind node and once filled the
  Docker VM; use small images for throwaway clusters, put large artefacts on
  the SSD, and prune `apps/*/target` after tests.

- **Loop 610 shipped:** multi-cluster deploy routing. Applications take a
  nullable `cluster` (create/update API, OpenAPI, client, CLI `ship --cluster`
  / `app-update --cluster`, MCP); unknown names are 422.
  `clusters::for_application`/`for_environment` resolve the registered client +
  namespace (local fallback), and `EnvironmentTarget`, `EnvironmentSecrets`,
  `CommandTarget`, and `OperatorDeployTarget` route the environment lifecycle,
  secrets, commands, and the deploy job. Managed resources/Reverb/previews stay
  local-only and are rejected with 422 for routed apps.
  Verified live: registered `alt` (`multicluster-probe`), created `probe-mc`
  with `cluster=alt`, environment + Secret + CR + Deployment landed in the alt
  namespace, deploy 230 succeeded with the pod `1/1 Running`, `default` stayed
  clean, database create on the routed app returned 422, and deleting the app
  removed the CR/Secret before the cluster and namespace were deleted.
  Tests **413** (control plane 272); client 233 models / 344 methods.
  `make ci` had drifted since the earlier loops (6 files unformatted plus 8
  clippy warnings in control-plane/operator code); this loop fixed them and
  `make ci` now passes end to end.
- **Loop 847 shipped (UI pass 2 — all remaining pages migrated, owner-approved
  for v0.1):** migrated all 31 remaining scaffold pages (Environments
  Show + subpages, Organizations Show/Index, Invitations, Databases/Caches/
  Queues/Buckets + ResourceGrants, Applications Resources/Import/Notifications,
  Routes, Schedules, Audit, Usage, Search, Deployments/Previews/Notifications/
  Platform/Profile) onto the shared shell/components. Every action is a pill
  button (no underlined text buttons), forms/fields/panels align, legacy
  wrappers/colour utilities/raw buttons removed. Verified `types:check`,
  `build`, restarted control plane, 25-route authenticated crawl 0 console
  errors/no overflow, field/action parity vs `HEAD` (0 missing across all 31
  files), refreshed screenshots in `/tmp/stratus-ui-shots/`, docs/07 note
  added. **Owner approved the UI for v0.1 on 2026-12-18**; UI gate checked
  in `docs/23` and commits pushed to `main`.
- **Loop 846 shipped (UI pass 1 — owner-approved for v0.1):** form-first
  operator UI foundation and core pages. Local-only `extract-taste`/
  `refine-taste` skills (MIT, gitignored) + five local taste canvases
  (`taste/{github,linear,spotify,netflix,shopify}`) synthesized into a dark
  operator theme (`resources/css/app.css`: tokens, shell, panels, pills,
  forms/labels/help/error, switches, badges, tables, alerts, responsive
  drawer, legacy compatibility layer). New `AppLayout` (sidebar/topbar/search/
  mobile nav/sign-out), shared `ui.tsx`/`icons.tsx`, redesigned auth templates
  (login/forgot/reset/2FA), `Dashboard`, `Applications/Show`,
  `Approvals/{Index,Show}`, `Tokens/Index`, `Users/Index` (aligned
  set-password input/button/delete row controls), restyled `AuditTimeline`,
  plus `Error` (404/403/429/500). Legacy scaffold pages inherit the dark shell via
  compatibility CSS. Verified: `npm run types:check`, `npm run build`, control
  plane restart on new manifest, headless Chrome screenshots desktop+mobile,
  21-route crawl 0 console errors/no overflow, form field/action parity.
  **Owner approved the UI for v0.1 on 2026-12-18** (`docs/23` gate checked).
- **Loop 844 shipped:** external application-registry hardening (ADR-0012).
  Control plane: `registry.rs` exposes `host()`/`insecure()`/credentials,
  scheme-aware API base URL (https unless insecure), optional
  `STRATUS_REGISTRY_CA_CERT`, `docker_config_json`, `image_uses_registry`, and
  `ensure_pull_secret` (idempotently applies `stratus-registry-pull`
  `kubernetes.io/dockerconfigjson`); `build_job.rs` writes a per-Job
  `-registry-auth` Secret (`config.json`) mounted at `/run/stratus-registry`
  with `DOCKER_CONFIG`, mounts optional CA ConfigMap, and writes buildkitd
  registry config (HTTP/CA) for both the output registry and the base-image
  registry; `deployment.rs` automatically adds/injects the generated pull
  secret into environment CR `imagePullSecrets`, deploy/schedule/post-deploy
  command Jobs, rollout/rollback; `build_plans.rs` uses the configured
  registry instead of a hardcoded host. Chart:
  `registry.credentials.{username,password}`, `registry.apiUrl`,
  `registry.insecure`, `registry.caCert` wired into the ConfigMap/Secret;
  bundled Zot stays HTTP, external defaults to HTTPS. Installer: k3s
  `STRATUS_REGISTRY_MODE=external` (+ URL/API URL/credentials/insecure/CA file)
  and `STRATUS_BUILDKIT_MODE=external`/`STRATUS_BUILDKIT_ADDR` flags with
  fail-closed validation. Tests/scripts: `scripts/chart-check.sh` asserts
  external registry/credentials/CA/bundled defaults; new
  `scripts/test-k3s-installer.sh` (fake helm/kubectl) wired into
  `scripts/ci-local.sh` and `ci.yml`; registry/build_job unit tests added
  (control plane **381** tests; domain 64). Docs 12/23/33/38 updated.
  Verification: `chart-check: all renders passed`, `k3s installer checks
  passed`, `cargo test --lib` 381 passed, release binary rebuilt via watchdog
  (SSD target). Live kind probe: authenticated Zot on host `127.0.0.1:5051`
  (`robot`/`s3cret`, 401 anonymous/200 auth), build Job for throwaway
  `loop844-ext` had `DOCKER_CONFIG=/run/stratus-registry`, `registry-auth`
  volume, and Secret `config.json` with correct registry host/base64 auth;
  buildkitd config resolved both push registry 5051 and HTTP base-image
  registry 5050. Full push/pull deploy did not complete: kind node disk filled
  during extraction (triggered OrbStack stop); recovery pruned node images,
  reloaded `moby/buildkit:rootless` after recreating missing snapshot dir
  6271, restored original launcher/operator/port-forwards. Cleanup: app
  `loop844-ext` deleted 204, `loop844_ext` dropped, Zot auth container/temp
  dir/git daemon removed, 0 Jobs, 6 default pods, apps `[siren]`, API health
  `ok`, staging HTTP **200**, disk **~3.6 GiB free** on `/` (~1.5 TiB SSD).
  Next candidate: finish live authenticated external-registry build/push/pull
  deploy proof.
- **Loop 843 shipped:** optional base-image digest pinning sourced from a
  release manifest. `packages/runtime-specs/{laravel-rust,php-laravel}.yaml`
  declare `base_image_manifest_key` (`rust`, `php-{php_version}-{server}`) and
  document `STRATUS_BASE_IMAGE_MANIFEST`. `apps/control-plane/src/services/build.rs`
  parses `release.base_images` from a schema-1 `scripts/release-artifacts.py`
  manifest, requires exactly the five keys with `sha256:<64 lowercase hex>`
  digests matching the reference digest and expected toolchain suffixes, and
  fails closed on malformed/unreadable input. Without an explicit
  `STRATUS_BUILD_BASE_IMAGE[_PHP]` override, build plans render
  `FROM <manifest reference>` and expose the resolved `base_image` (added to
  BuildPlan, OpenAPI, and the regenerated Rust client). Deploy preflight
  validates the manifest before enqueue (422, no deployment row). Tests: 5 new
  control-plane build tests; `test-php-image.py` updated for the loop-842
  workflow matrix entries and new spec keys; `test-release-publishing.py`
  checks spec keys. Live verified on kind: rebuilt control plane on SSD
  (`elapsed=140.9s`, copied new inode), manifest launcher pinned siren
  `rust:1.100-bookworm@sha256:35acc30…` and throwaway PHP app
  `php:8.6-fpm-bookworm@sha256:c7931801…`; malformed manifest returned 422 for
  build-plan and staging deploy preflight with latest deployment unchanged;
  throwaway app deleted; restored launcher overrides and health/staging
  HTTP/HTTPS **200**; 6 default pods, 0 Jobs, 0 CronJobs, 4 certs, apps
  `[siren]`, Zot catalog `[siren, stratus/php, stratus/rust]`, disk
  **~2.9 GiB free** on `/`. Full SSD `make ci` passed through
  `==> All CI checks passed` (domain 64, control plane 378, operator 36,
  gateway 50, client 5, secrets 10, docs 54 pages/55 links deterministic).
  Next candidate: none unblocked — remaining items are owner/environment
  decisions (first `v0.1.0` tag push/legacy GHCR cleanup, real-host install,
  multi-node HA, public ACME/DNS, Zot/BuildKit install decision, shared Reverb
  presence).
- **Loop 842 shipped:** Images `workflow_dispatch` ergonomics. `images.yml`
  now takes `images` (comma/space-separated: `all`, `control-plane`,
  `operator`, `gateway`, `wake-proxy`, `rust-base`, `php-base`,
  `php:8.5-fpm`, `php:8.5-octane`, `php:8.6-fpm`, `php:8.6-octane`, `chart`)
  and `force_all` (boolean, default `false`). Explicit `images` bypasses diff
  detection and builds exactly the selection; unknown selectors exit non-zero
  in the `changes` job before any build starts. `force_all=true` with empty
  `images` selects everything (old dispatch behavior). With both empty, a
  manual dispatch diffs `HEAD^..HEAD` (ignoring Markdown) like a push, and a
  root commit falls back to all targets; push diffing is unchanged.
  `scripts/test-release-publishing.py` extracts and executes the workflow's
  inline selection logic against temporary git repos (explicit selection,
  `all`, `php-base,rust-base`, `force_all`, invalid selector error, default
  dispatch diff, push parity, Octane-only tags, root fallback). Docs
  38/20/23/18/07/19 updated. Verified offline: `release publishing checks
  passed`, `vulnerability gate checks passed`, `action pins ok: 65 references
  (11 actions) in 6 files`, `legacy GHCR cleanup checks passed`,
  `test-secret-scan.py` 7 tests OK, all 5 workflows YAML parsed,
  `bash -n scripts/ci-local.sh` ok. Live stack unchanged (6 default pods / 18
  total, 0 Jobs, 0 CronJobs, apps `[siren]`, API health **401/200**
  `{"status":"ok","database":true,"organizations":1,"version":"0.1.0"}`,
  staging HTTP/HTTPS **200**, Zot catalog `[siren, stratus/php, stratus/rust]`,
  4 certs, disk **~2.9 GiB free** on `/`); no service rebuild/restart and no
  workflow dispatched. Next candidate: base-image digest pinning in runtime
  specs (optional); first `v0.1.0` tag push and legacy GHCR cleanup remain
  owner decisions.
- **Loop 841 shipped:** legacy GHCR tag cleanup tooling. Added
  `scripts/ghcr-legacy-cleanup.py` (`plan` default; `apply` requires
  `--confirm-delete-legacy`) listing versions of `stratus/control-plane`,
  `operator`, `gateway`, `wake-proxy`, and `charts/stratus` through the GitHub
  Packages API. Base-image packages `stratus/rust`/`stratus/php` are never
  queried; `main`, full 40-char `sha-*`, untagged/unknown tags, and versions
  matching local `vX.Y.Z` git tags (plus any version carrying a protected tag)
  are kept; only versions whose tags are all legacy short `sha-*`/`0.1.0` are
  deleted, and API errors abort non-zero. Added
  `.github/workflows/ghcr-cleanup.yml` (`workflow_dispatch` only, `apply`
  default false, typed `confirm=delete-legacy-ghcr-tags` guard, pinned
  checkout `fetch-depth: 0`, `contents: read`/`packages: write`) and
  `scripts/test-ghcr-cleanup.py` fake-API suite (plan/pagination, release
  protection, auth failures without token leakage, unconfirmed/confirmed
  apply, delete-failure abort, workflow/CI wiring, pin count). Wired test
  into `ci-local.sh`/`ci.yml`; docs 20/23/38 updated, docs 07/19 record added.
  Verified: `legacy GHCR cleanup checks passed`,
  `release publishing checks passed`,
  `action pins ok: 65 references (11 actions) in 6 files`,
  `vulnerability gate checks passed`, secret-scan 7 tests OK, docs-site 5
  tests OK (54 pages/55 links deterministic), Ruby YAML parse of all 5
  workflows ok, `bash -n scripts/ci-local.sh`. No deletion executed against
  GHCR; live stack unchanged (6 default pods, 0 Jobs, 0 CronJobs, apps
  `[siren]`, health 401/200 **ok**, staging HTTP/HTTPS **200**, Zot catalog
  `[siren, stratus/php, stratus/rust]`, disk **~2.9 GiB free** on `/`); no
  service rebuild/restart. Next candidate: publishing workflow
  ergonomics/speed (optional dispatch inputs / caching). Actual legacy `0.1.0`
  GHCR deletion remains owner-bound.
- **Loop 840 shipped:** dependency/image vulnerability scanning gate.
  Added `scripts/vulnerability-policy.json` (`stratus-default`: block
  CRITICAL always, block HIGH when a fix exists, report MEDIUM/LOW/UNKNOWN
  and unfixed HIGH, exceptions require package/justification/expiry within 90
  days) and dependency-free `scripts/vuln-gate.py` (`--check-policy` validates
  the policy, `--report` parses Trivy JSON, fails closed on malformed reports
  or non-vulnerability findings, applies active exceptions, writes a JSON
  summary, exits non-zero on blockers). Wired Trivy (`aquasecurity/trivy-action`
  pinned `ed142fd0… # v0.36.0`, `scanners: vuln`, `format: json`,
  `exit-code: "0"`, `ignore-unfixed: false`) into CI repository dependency
  scanning (`ci.yml` `vulnerability` job) and into every pushed runtime/base
  image digest in `images.yml`/`release.yml`, each followed by
  `scripts/vuln-gate.py --report … --output …`. Added
  `scripts/test-vuln-gate.py` (offline policy/gate/exception/malformed-report/
  workflow assertions), wired into `ci-local.sh` and CI `shell`;
  `test-release-publishing.py` adds Trivy action pin snapshot counts. Docs
  20/23/38 updated. Verification: policy check ok, `vulnerability gate checks
  passed`, `action pins ok: 64 references (11 actions) in 5 files`,
  `release publishing checks passed`, shell/YAML syntax ok, full SSD `make ci`
  passed (`All CI checks passed`). Live stack
  unchanged (6 default pods, 0 Jobs, 0 CronJobs, apps `[siren]`, API health
  401/200, staging HTTP/HTTPS 200, Zot catalog `[siren, stratus/php,
  stratus/rust]`, disk **~2.9 GiB free** on `/`); no service rebuild/restart.
  Next candidate: legacy GHCR tag cleanup tooling.
- **Loop 839 shipped:** pinned every remote GitHub Action reference in
  `.github/workflows/` (`ci`, `images`, `provider-release`, `release`) to its
  full 40-char commit SHA with a trailing version comment (58 references,
  10 actions; annotated `azure/setup-helm@v5` peeled to commit
  `2f5e7bc6…`; `dtolnay/rust-toolchain@1.100` branch head pinned to
  `be52e43a…`). Added `scripts/check-action-pins.py` (requires full lowercase
  SHAs, version comments, and consistent pins; exempts local `./` actions) and
  wired it into `scripts/ci-local.sh` and the CI `shell` job. Updated
  `scripts/test-release-publishing.py` with the workflow pin snapshot and
  unpinned/short/uncommented/inconsistent fixture checks. Documented the pin
  table and update procedure in docs 38, launcher checklist docs 23, testing
  gates docs 20, and indexed loop 839 in docs 19. Verification: Ruby YAML parse
  of all 4 workflows ok, `bash -n scripts/ci-local.sh`, `py_compile` clean,
  `check-action-pins.py` -> `action pins ok: 58 references (10 actions) in 5
  files`, `test-release-publishing.py` -> `release publishing checks passed`,
  `test-secret-scan.py` 7 tests OK, `make docs-check` 5 tests OK (54 pages,
  55 links, deterministic). Live stack unchanged (6 default pods, 0 Jobs,
  health 401/200, staging HTTP/HTTPS 200, Zot catalog `[siren, stratus/php,
  stratus/rust]`, disk **~2.9 GiB free** on `/`); no service rebuild/restart.
  Next candidate: dependency/image vulnerability scanning gate.
- **Loop 838 shipped:** docs-only verification-index refresh. Updated
  `docs/19-verification-index.md` so loops **831-837** are indexed with current
  `docs/07-m1-cluster-validation.md` heading offsets: added **831**
  (Pre-release sha tags and unique dev chart versions, `13871`, heading
  retitled from the old "loop 830 follow-up" label to `loop 831`), added the
  missing docs-only **832** record in docs/07 (Publishing and release
  procedure documentation, `13901`), and added **835** (Full local CI parity,
  `14027`), **836** (Offline release-artifact verifier, `14056`), **837**
  (Release publish verification gate, `14103`) while correcting **833**
  (`13916`) and **834** (`13964`) after the inserted 832 section. Also
  replaced the loop-837 "fill from docs/08" placeholder with its real next
  candidate. Verification: script check of all index rows >= loop 780 against
  the current docs/07 headings reported zero mismatches; `make docs-check`
  passed (`test-docs-site.py` 5 tests OK; `docs-site.py --check`: 54 pages, 55
  links, deterministic archive). No source rebuild or service
  restart. Live stack unchanged: 6 default pods, 0 Jobs, apps `[siren]`, 4
  env CRs, 4 certs, Zot catalog `[siren, stratus/php, stratus/rust]`, API
  health **401/200** (`{"status":"ok","database":true,"organizations":1,
  "version":"0.1.0"}`), staging HTTP/HTTPS **200**, disk **~2.9 GiB free** on
  `/` (~1.5 TiB free on the SSD). Next candidate: none unblocked — first real
  `v0.1.0` tag push/legacy GHCR tag cleanup and the remaining v0.1/v1.0 items
  (real host, multi-node HA, public ACME/DNS, shared Reverb presence) are
  owner/environment decisions; a fresh loop should exit cleanly with
  `NO_UNBLOCKED_CANDIDATES` unless a decision unlocks one.
- **Loop 837 shipped:** wired `scripts/verify-release.py` into the
  `.github/workflows/release.yml` publish job as a "Verify the assembled
  release bundle" step after `assemble-release.sh` and before the artifact
  upload / `gh release create`, pinned with `--expect-version
  "$RELEASE_VERSION"`, `--expect-tag "$RELEASE_TAG"`, and `--expect-commit
  "$GITHUB_SHA"`. `scripts/test-release-publishing.py` now asserts the publish
  job runs the verifier with those flags before `gh release create`, and runs
  `verify-release.py` on the stubbed end-to-end assembly output (release
  directory and tarball) with `release publishing checks passed`. Docs 38 and
  07 updated. Full local CI gate on the SSD target
  (`STRATUS_CI_SKIP_DISK_CHECK=1
  STRATUS_CI_TARGET=/Volumes/PortableSSD/stratus-ci-target make ci`) exited 0
  with `==> All CI checks passed`: domain 64, control plane 373, operator 36,
  gateway 50 (33 lib + 17 bin), client 5, secrets 10, provider, release
  publishing/verify-release/dry-run/GHCR checks, SBOM + secret scan, docs-site
  5, shell/YAML/Helm, no source drift beyond this loop's edits. No service
  rebuild/restart. Live stack unchanged: 6 default pods, 0 Jobs, apps
  `[siren]`, API health **401/200** (`{"status":"ok","database":true,
  "organizations":1,"version":"0.1.0"}`), staging HTTP/HTTPS **200**, disk
  **~2.9 GiB free** on `/` (~1.5 TiB free on the SSD). Next candidate: refresh
  `docs/19-verification-index.md` so loops 831-837 are indexed with current
  docs/07 line offsets (first real `v0.1.0` tag push remains an owner
  decision).
- **Loop 836 shipped:** added the offline release-artifact verifier
  `scripts/verify-release.py` plus its 9-test offline suite
  `scripts/test-verify-release.py` (wired into `scripts/ci-local.sh` and
  `.github/workflows/ci.yml`). It accepts a release tarball or extracted
  release directory and validates `release-manifest.json` (schema/tool,
  version matching tag, 40-hex commit, digest-pinned runtime images, chart
  `charts/stratus`, five base-image toolchain refs, artifact sizes/SHA-256,
  CycloneDX SBOM metadata/components, clean secret-scan metadata),
  `SHA256SUMS` exact file set/hashes, and bundle members (exact member list,
  matching bytes, rejects duplicates/symlinks/absolute/path traversal, stray
  directory files, renamed bundles). `--expect-version`/`--expect-tag`/
  `--expect-commit` enforce the expected release. `scripts/release-dry-run.sh`
  now validates through `verify-release.py` instead of an inline block; docs
  38 and 07 updated. Verified live: `python3 scripts/test-verify-release.py`
  passed (9 tests incl. compatibility output from
  `scripts/release-artifacts.py`), `test-release-publishing.py` and
  `test-release-dry-run.py` passed; live
  `STRATUS_COSIGN=/tmp/cosign STRATUS_ZOT_STORAGE=/Volumes/PortableSSD/stratus-zot/registry ./scripts/release-dry-run.sh`
  exited 0 with `verified release v0.1.0: manifest, SHA256SUMS, and bundle
  validated` (commit `4f31f3c9…`, 6 bundle files, 4 artifacts, SBOM 789
  components, 740 scanned files, chart `sha256:56ddefcd…`) and restored the
  Zot catalog to `[siren, stratus/php, stratus/rust]`. Live stack unchanged:
  6 default pods, 0 Jobs, apps `[siren]`, API health **401/200**, staging
  HTTP/HTTPS **200**, disk **~2.9 GiB free** on `/`. Next candidate: wire
  `scripts/verify-release.py` into the `release.yml` publish job before
  `gh release create`, assert it in `test-release-publishing.py`, then run
  full SSD `make ci`.
- **Loop 835 shipped:** ran the full local CI gate with the SSD target:
  `STRATUS_CI_SKIP_DISK_CHECK=1
  STRATUS_CI_TARGET=/Volumes/PortableSSD/stratus-ci-target make ci` exited 0
  through `All CI checks passed`. Domain fmt/clippy/test **64**; shell/YAML
  syntax; backup-control-plane tests; fleet rehearsal **2**; capacity-plan
  **7**; secret-scan/release-artifacts **7**; docs-site **5** (54 pages,
  55 links, 734695 archive bytes, deterministic); PHP image matrix; release
  publishing; GHCR rehearsal; release dry-run checks; CLI/MCP/gateway
  fmt+check/tests (gateway **50** = 33 lib + 17 bin); generated Rust client
  **5** and zero `git diff` after regeneration; Terraform provider gofmt/vet/
  tests + release package; SBOM check + secret scan; secrets **10**; control
  plane clippy/fmt/tests **373**; operator clippy/fmt/tests **36**. No source
  drift (`git status` clean) and no service rebuild/restart. Final live state:
  6 default pods, 0 Jobs, 0 CronJobs, apps `[siren]`, API health
  **401/200** (`{"status":"ok","database":true,"organizations":1,"version":"0.1.0"}`),
  staging HTTP/HTTPS **200**, Zot catalog `[siren, stratus/php,
  stratus/rust]`, disk **~2.9 GiB free** on `/`. Next candidate: add an
  offline release-artifact verifier (`scripts/verify-release.py` + test)
  that validates a downloaded release bundle (`release-manifest.json`
  refs/digests, `SHA256SUMS`, bundle file list) so users and CI can check a
  GitHub Release before installing; wire it into CI/docs.
- **Loop 834 shipped:** added the local release drill `make release-dry-run`
  (`scripts/release-dry-run.sh`, helper `scripts/stub-oci-image.py`, offline
  test `scripts/test-release-dry-run.py`). The drill validates the tag via
  `verify-release-tag.py`, generates a throwaway local cosign key, runs
  `chart-publish.sh` with explicit `STRATUS_CHART_VERSION=X.Y.Z` and a new
  `STRATUS_CHART_OUTPUT` temp directory into the throwaway
  `127.0.0.1:5050/release-dry-run` Zot repository, pushes minimal stub OCI
  manifests for the four runtime and five base images (writing real registry
  digests to `build-<name>.json`), signs/attests all ten refs with the local
  key, runs `assemble-release.sh` with `STRATUS_GHCR_REGISTRY` pointed at the
  throwaway repo, validates `release-manifest.json`/`SHA256SUMS`/bundle, and
  deletes every manifest plus optional physical Zot directory
  (`STRATUS_ZOT_STORAGE`). `scripts/chart-publish.sh` now supports
  `STRATUS_CHART_OUTPUT`. Offline `python3 scripts/test-release-dry-run.py`
  passed against an in-process fake registry with stubbed helm/docker/cosign
  (10 sign + 10 attest + 10 verify + 10 verify-sbom calls; mismatched tag
  rejected). Live on local Zot (`STRATUS_COSIGN=/tmp/cosign
  STRATUS_ZOT_STORAGE=/Volumes/PortableSSD/stratus-zot/registry
  ./scripts/release-dry-run.sh`): tag `v0.1.0`, commit `8fac21d7…`, chart
  `sha256:2400ddee…`, runtime stubs `29b737fc…`/`151e73b1…`/`83b0a184…`/
  `080027f9…`, base stubs `d7dfeb43…`/`5d194b14…`/`cd839ed5…`/`42bc4b4f…`/
  `e662aa17…`; assemble made 20 verifications, SBOM 789 components, secret
  scan clean (737 files), manifest/checksums/bundle validated;
  catalog restored to `[siren, stratus/php, stratus/rust]` and no
  `release-dry-run` directory. No service rebuild/restart. Final live state:
  6 default pods, 0 Jobs, apps `[siren]`, API health **401/200**, staging
  HTTP/HTTPS **200**, disk **~2.9 GiB free** on `/`. Next candidate: run full
  `make ci` with the SSD target after loop 834 (validates the new shell/Python
  checks and full parity); first real `v0.1.0` tag push + legacy GHCR tag
  cleanup remains an owner decision.
- **Loop 833 shipped:** implemented the tag-triggered release workflow from
  `docs/38`. Added `.github/workflows/release.yml` on `v*` tags with
  `validate` (`scripts/verify-release-tag.py` enforces `vX.Y.Z` matching
  `deploy/helm/stratus/Chart.yaml`), `images` (all four runtime images,
  multi-arch, immutable `X.Y.Z` + `sha-<full SHA>` tags, never `main`, keyless
  sign/verify + SBOM attest/verify under `release.yml@refs/tags/vX.Y.Z`),
  `chart` (`STRATUS_CHART_VERSION=X.Y.Z`, keyless tag identity), and `publish`
  (`scripts/assemble-release.sh` verifies images/chart with release identity
  and the five base images `rust:1.100-bookworm` +
  `php:{8.5,8.6}-{fpm,octane}-bookworm` with the main `images.yml` identity,
  then calls `scripts/release-artifacts.py --tag --commit --chart --image
  --base-image` for a digest-pinned `release-manifest.json`, fresh SBOM/secret
  scan, `SHA256SUMS`, and bundle; uploads it and runs
  `gh release create "$GITHUB_REF_NAME" dist/release/* --generate-notes
  --verify-tag`). `images.yml` and `release.yml` now share ref-independent
  publish concurrency groups (`image-<name>-publish`,
  `image-rust-base-publish`, `image-php-<tag>-publish`, `chart-publish`) so
  main and tag publishes serialize. Updated `docs/38` (release procedure,
  identity, checklist), `docs/18`, `docs/23`, `docs/12`; added
  `verify-release-tag.py`/`assemble-release.sh` to `ci-local.sh`/`ci.yml` and
  `test-secret-scan.py` release-metadata coverage. Verified offline:
  `python3 scripts/test-release-publishing.py` passed (tag accept/mismatch/
  non-semver; stubbed `assemble-release.sh` run verified 20 cosign calls, 10
  release identity + 10 main identity, and manifest digests),
  `test-secret-scan.py` **7 tests OK**, `test-ghcr-rehearsal.py` passed,
  `test-php-image.py` ok, `test-docs-site.py` 5 ok, `docs-site.py --check`
  54 pages/55 links deterministic, `bash -n` and Ruby YAML parse clean. No
  `v*` tag pushed and no GitHub Release exists yet; first real release run
  awaits the release decision and legacy `0.1.0` tag cleanup. Live stack
  unchanged: 6 default pods, 0 Jobs, apps `[siren]`, API health **401/200**
  (`{"status":"ok","database":true,"organizations":1,"version":"0.1.0"}`),
  staging HTTP/HTTPS **200**, Zot catalog `[siren, stratus/php, stratus/rust]`,
  disk **~2.9 GiB free** on `/` (**~2.7 GiB** in the kind node). No service
  rebuild or restart. Next candidate: add a local release drill
  (`make release-dry-run` / script + offline test) that runs
  `verify-release-tag.py`, `chart-publish.sh` with an `X.Y.Z` override into a
  throwaway local Zot repository, and `assemble-release.sh` with local-key
  cosign + stubbed image metadata to validate the whole release manifest/bundle
  against a real registry without pushing a GitHub tag.
- **Loop 830 shipped:** verified the published GHCR supply-chain artifacts and
  pushed the loop-828/829 milestone. Pushed `88130e4..ef908e9` to `main`; CI
  run **50296267864** completed success and Images run **50296267692** (chart
  job only, triggered by `scripts/cosign-release.sh`) completed success.
  Keyless `scripts/cosign-release.sh verify-sbom` with `/tmp/cosign` exited 0
  for chart `ghcr.io/flakolefluk/stratus/charts/stratus@sha256:9d661011cf6385fa6e1bfc6441cc264a51968b1e1c136e1fa2b6b76932faa48c`
  and decoded a CycloneDX 1.5 predicate with 789 components (Fulcio identity
  `https://github.com/flakolefluk/stratus/.github/workflows/images.yml@refs/heads/main`,
  workflow SHA `ef908e9`); `verify` on the same digest also passed. Images run
  **50289338178** finished gateway at 12:35Z, and keyless `verify` passed for
  gateway `sha256:0260e33da84fc82634f250d98338640e5c564c9c02c6c798fd89ce47a8d30246`,
  operator `sha256:339749062ea4bb374ab172c46302bf402526a028bca6189715cb37a517d3ea72`,
  and wake-proxy `sha256:d11cecac45c2a32dcdea7c6799710b80087b28425c0c48332a3a25ccdb4e07f5`;
  `verify-sbom` for gateway/wake-proxy reported `no matching attestations` as
  expected (that run was dispatched before loop 829's attestation change).
  The control-plane multi-arch job was still building after 52 minutes, so
  `0.1.0` still resolves to the unsigned `sha256:91a44ccc…` digest and the
  digest-pinned rehearsal cannot yet run with default image verification.
  Offline `test-release-publishing.py`, `test-ghcr-rehearsal.py`, and
  `test-php-image.py` pass; no source changes and no service rebuild/restart.
  Final live state: 6 default pods, 0 Jobs, apps `[siren]`, Zot catalog
  `[siren, stratus/php, stratus/rust]`, API health 401/200, staging
  HTTP/HTTPS 200, disk **~2.9 GiB free** on `/` (kind node **~2.7 GiB**).
  Next candidate: when Images run **50289338178**'s control-plane job finishes
  and re-tags `0.1.0` with a signed digest, record the digest and rerun
  `STRATUS_REHEARSAL_VERIFY_IMAGES=1 STRATUS_COSIGN=/tmp/cosign make
  ghcr-rehearsal` (then remove the four pulled GHCR images from the kind node).
- **Loop 829 shipped:** CycloneDX SBOM attestations for published images and
  the OCI chart. `scripts/cosign-release.sh` gained
  `attest-sbom <ref> <sbom.cdx.json>` and `verify-sbom <ref>` (keyless via
  GitHub OIDC or offline local key with `STRATUS_COSIGN_KEY`); `verify-sbom`
  decodes the in-toto statement and rejects anything that is not a CycloneDX
  SBOM. All four `Images` publishing jobs (multi-arch first-party images, Rust
  base, PHP base, chart) attest and verify their `dist/sbom.cdx.json`.
  `scripts/test-release-publishing.py` covers workflow counts, keyless/key
  argument shapes, usage errors, and non-CycloneDX rejection; offline tests
  passed. Live on local Zot: throwaway `probe-attest` image and
  `probe-chart/stratus:0.1.0` each attested and verified with a throwaway
  local cosign key using the repo SBOM (789 components: 698 Cargo.lock + 91 Go
  modules; decoded predicate CycloneDX 1.5), wrong key and missing attestation
  failed (`rc=1`), and published GHCR chart keyless verification still passed
  (`sha256:3877117f…`). Cleanup removed the four probe manifests (`202`), SSD
  directories, and temp key/SBOM files; catalog `[siren, stratus/php,
  stratus/rust]`. No service rebuild/restart. Final live state: 6 default pods,
  0 Jobs, apps `[siren]`, 4 certs, staging deployment 250, `/up` 200, API
  health 401/200, staging HTTP/HTTPS 200, disk **~2.9 GiB free** on `/`.
  Next candidate: once `Images` run **50289338178** finishes the remaining
  gateway/control-plane builds and signs their `0.1.0` digests, rerun
  `make ghcr-rehearsal` with default image verification
  (`STRATUS_REHEARSAL_VERIFY_IMAGES=1 STRATUS_COSIGN=/tmp/cosign`); after the
  next push runs the chart job with loop-829 attestation, verify the published
  GHCR chart SBOM attestation keyless with `scripts/cosign-release.sh
  verify-sbom`.
- **Loop 828 shipped:** published GHCR install rehearsal on kind. Added
  `scripts/rehearse-ghcr-install.sh` (`make ghcr-rehearsal`) and offline
  `scripts/test-ghcr-rehearsal.py` (wired into `ci-local.sh` and `ci.yml`).
  The script resolves the published chart + four first-party image digests
  from GHCR (or digest env overrides), verifies the chart keyless and every
  image digest when `STRATUS_REHEARSAL_VERIFY_IMAGES=1` (default; 0 skips
  per-image verification with a warning for pre-signing digests), installs the
  signed OCI chart pinned by digest
  (`oci://ghcr.io/flakolefluk/stratus/charts/stratus@sha256:...`) with all
  four images pinned by digest, checks all pod images are `@sha256:`,
  smoke-runs the published operator and wake-proxy images, checks console
  `/up` + `/api/health` + gateway, and removes release/namespace/database. The
  operator Deployment is disabled for co-located rehearsals to avoid a second
  cluster-wide operator. Docs updated in `docs/12`, `docs/19`, `docs/20`, and
  `docs/07`.
  Verified live: `python3 scripts/test-ghcr-rehearsal.py` passed;
  `STRATUS_COSIGN=/tmp/cosign STRATUS_REHEARSAL_VERIFY_IMAGES=0
  ./scripts/rehearse-ghcr-install.sh` verified signed chart
  `sha256:3877117f9eea4bab9758267bffda8f3f4a94d2d8a0eb3d3d5237f1bade562a76`
  keyless and installed it in `ghcr-probe` with pinned control-plane
  `sha256:91a44ccc...`, operator `sha256:c0bedb2d...`, gateway
  `sha256:eeaaf343...`, wake-proxy `sha256:d11cecac...`; console `/up` 200 and
  `/api/health` 200 `{"status":"ok","database":true,"organizations":0,"version":"0.1.0"}`,
  gateway unknown host 404, operator/wake-proxy smoke pods started, all pod
  images digest-pinned; cleanup removed release, namespace, database, and the
  four pulled GHCR images from the kind node. Cosign keyless also verified
  signed `rust:1.100-bookworm` (`sha256:3e08dbcf...`), `wake-proxy:0.1.0`
  (`sha256:d11cecac...`), and `php:8.5-fpm-bookworm` (`sha256:153bc44b...`).
  `Images` run **50289338178** is still building multi-arch gateway/operator/
  control-plane, so their previous `0.1.0` digests are unsigned until it
  finishes and re-tags `0.1.0` (wake-proxy and php 8.5 fpm already finished
  and are signed). No service rebuild/restart needed. Final live check: 6
  default pods, 0 Jobs, apps `[siren]`, staging deployment 250, API health
  401/200, staging HTTP/HTTPS 200, Zot catalog `[siren, stratus/php,
  stratus/rust]`, disk **~2.9 GiB free** on `/` and **~2.7 GiB** in the kind
  node; `/tmp/cosign` v2.4.3 kept for the next verification (rebuild if
  missing). Next candidate: wait for `Images` run **50289338178** to finish
  and re-sign the gateway/operator/control-plane `0.1.0` digests, then rerun
  `make ghcr-rehearsal` with default image signature verification
  (`STRATUS_REHEARSAL_VERIFY_IMAGES=1`, `STRATUS_COSIGN=/tmp/cosign`) and
  record the four signed digests.
- **Loop 827 shipped:** keyless cosign signing/verification in Images plus
  chart OCI publishing to GHCR. `images.yml` now has `id-token: write`,
  installs cosign v2.4.3 in all four publishing jobs, records buildx digests
  via `--metadata-file`, and signs/verifies each image digest and the pushed
  chart digest keyless through `scripts/cosign-release.sh` with the exact
  GitHub OIDC identity. New `chart` job publishes via `scripts/chart-publish.sh`
  (now writes `dist/chart-digest.txt`), uploads `release-chart` artifacts
  (chart, docs, SBOM, secret scan, manifest, sums, bundle, digest), and is
  selected by `changes` on `deploy/helm/**` or chart/release script changes.
  `scripts/chart-sign.sh` supports `STRATUS_COSIGN_KEYLESS=1` and fixed cosign
  v2.4 flags (`--insecure-ignore-tlog=true` for offline key verify, removed
  `--use-signing-config`); `scripts/test-release-publishing.py` covers the
  workflow wiring and script arguments and runs in `ci-local.sh`/`ci.yml`.
  Local verification: release-publishing test passed, actionlint clean,
  `chart-publish.sh` pushed/read back chart `0.1.0` to local Zot
  (`sha256:d045ca33…`) and real cosign signed/verified it through both scripts;
  Zot test manifests/signature removed (catalog baseline `[siren,
  stratus/php, stratus/rust]`), temp keys removed. Live Actions: first push's
  chart job published but signature upload needed GHCR Docker auth; fixed with
  `docker/login-action@v3` (commit `9fa66d7`). `workflow_dispatch` run
  **50289338178** published/signed the chart and rust base; local cosign
  verified both chart `0.1.0` and `rust:1.100-bookworm` keyless; CI
  **50289264798** passed. The other eight multi-arch image jobs in that run
  were still in their build/push step at loop close (verify completion in the
  run). Live stack: `/up` 200, API
  401/200, staging HTTP/HTTPS 200, 6 default pods, 0 Jobs, apps `[siren]`,
  staging deployment 250, disk **~3.2 GiB free** on `/`; port-forwards
  restarted detached. Next candidate: install rehearsal from the published
  GHCR image defaults with pinned digests (and verify signed chart/image
  artifacts with cosign) on kind.
- **Loop 826 shipped:** made the repository public under Apache-2.0 and
  switched official publishing to GHCR (`ghcr.io/flakolefluk/stratus/*`).
  Recorded the registry decision in ADR-0008 and `docs/33`; updated runtime
  specs, domain/control-plane build defaults, chart values/README/Chart
  metadata, k3s installer defaults (now always applying `STRATUS_IMAGE_TAG`),
  chart publish/sign defaults, image/PHP fixtures, tests, and docs/01/03/04/10/
  12/23/37 to the new namespace. Rewrote `.github/workflows/images.yml` to log
  in with `GITHUB_TOKEN`, build multiarch (`linux/amd64,linux/arm64`) and push
  `control-plane`, `operator`, `gateway`, and `wake-proxy` tagged with the
  chart version, `main`, and `sha-<short>`, plus `rust:1.100-bookworm` and all
  four `php:{8.5,8.6}-{fpm,octane}-bookworm` images, uploading SBOM/secret-scan
  artifacts (also fixed duplicate PHP SBOM artifact names). Fixed broken
  Dockerfiles exposed by the first real workflow runs: control-plane copies
  `crates/secrets` and `packages/api/openapi.yaml`, operator copies
  `crates/secrets`, gateway drops racing shared cargo cache mounts, and
  wake-proxy builds a static musl binary in an Alpine multi-stage builder from
  the repo root. Added changed-image detection (`changes` job) so pushes build
  only affected images (markdown ignored; PHP FPM vs Octane inputs tracked
  separately) while `workflow_dispatch` force-builds all (workflow-only push
  run 50217802546 passed in 8s with all builds skipped). Verified repo
  public via `gh repo view` (Apache-2.0); GitHub Actions CI runs **50216156111**
  on `9346012` (5m16s) and **50217802539** on `7c5e25b` (7m22s) passed;
  Images run **50216156320** on `9346012` passed all 9 jobs and published
  multi-arch OCI indexes to GHCR: first-party tags `0.1.0`, `main`,
  `sha-9346012` (wake-proxy also `sha-5a0a7a2`), `rust:1.100-bookworm`, and
  `php:{8.5-fpm,8.6-fpm,8.5-octane,8.6-octane}-bookworm`, all publicly
  readable via anonymous GHCR tokens. Local `make ci` passed (domain 64,
  control plane 373, operator 36, gateway 50, client 5, secrets 10, provider,
  SBOM/secret scan, docs site, shell/YAML, chart); no local live-stack rebuild
  was needed because only registry defaults, Dockerfiles, workflow, and docs
  changed. Next candidate: keyless cosign signing/verification in Images +
  chart OCI publishing, and install rehearsal from published GHCR defaults.
- **Loop 825 shipped:** covered HTTPS `www.<apex>` custom-domain certificates.
  `apps/control-plane/src/services/certificates.rs::dns_names` adds
  `www.<apex>` for apex hostnames (not `www.*`, single-label, or IP
  literals) to both local-CA and cert-manager issuance; unit test
  `apex_domains_also_cover_the_www_alias`. `services/gateway/src/tls.rs`
  resolves SNI exact → wildcard → `www.<apex>` apex certificate before the
  default (unit test `resolves_exact_wildcard_and_www_apex_certificates`).
  Tests control plane **373** (+1), gateway **50** (33 lib + 17 bin).
  Rebuilt the control plane release via watchdog on the SSD warm target
  (78.8s) and restarted detached with `/tmp/start-cp-keyfile.sh`; compiled the
  gateway Linux binary inside Docker from the Zot rust builder (1m44s, target
  on SSD), layered it onto the current `gateway:linux` exported from kind,
  imported into kind (`sha256:d35d3292…`), rolled the deployment, and
  restarted port-forwards detached. Live on kind with throwaway
  `laravel-rust` app `loop825-www` / env `loop825-www-main` (prebuilt
  `host.docker.internal:5050/siren:manual-250`, deployment **370** succeeded)
  and domain `loop825.php.test`: `POST /api/domains/loop825.php.test/certificate`
  **200** (`cert-manager:stratus-ca`), Certificate CR `dnsNames`
  `["loop825.php.test","www.loop825.php.test"]` Ready, target Secret SAN
  `DNS:loop825.php.test, DNS:www.loop825.php.test`, openssl `www` SNI verified
  with the local CA; HTTPS apex `/up` **200**; HTTPS `www` `/up?probe=1`
  **308** `https://loop825.php.test:18443/up?probe=1` with
  `ssl_verify_result=0` and `curl -L` **200** `num_redirects=1`; HTTP apex
  **200**, HTTP www **308** `http://loop825.php.test/up?probe=1`; staging
  HTTP/HTTPS **200**. Cleanup: app delete **204** with no loop825
  Environment/Deployment/pod/Secret/Domain/Certificate/target Secret; gateway
  cert secret back to 13 baseline keys and final pod loaded **3** per-domain
  certs; host Docker gateway/rust-builder images and temp files removed;
  port-forwards restarted. Final: 6 pods, 0 Jobs, apps `[siren]`, 4 certs,
  Zot catalog `[siren, stratus/php, stratus/rust]`, API health **401/200**,
  staging HTTP/HTTPS **200**, disk **~3.7 GiB free** on `/` (Docker VM
  **3.4 GiB**).
- **Loop 824 shipped:** ran the full local CI gate with the SSD target and
  disk guard skipped (`STRATUS_CI_SKIP_DISK_CHECK=1
  STRATUS_CI_TARGET=/Volumes/PortableSSD/stratus-ci-target make ci`) ->
  **All CI checks passed** (exit 0), confirming fmt/clippy/test parity after
  loop 823's gateway change with no source drift and no fixes required. Covered
  domain **64**, gateway **49** (33 lib + 16 bin), generated Rust client **5**
  with no generator diff, control plane **372** lib tests + clippy/fmt, operator
  **36** + clippy/fmt, secrets **10**, Terraform provider gofmt/vet/tests and
  release packaging, SBOM/secret scan, shell/Python script tests, YAML/Helm
  templates, and docs-site **53 pages / 54 links**. No rebuild or restart
  needed. Live re-check: 6 default pods, 0 Jobs, apps `[siren]`, 4 certs,
  Zot catalog `[siren, stratus/php, stratus/rust]`, API health **401/200**,
  staging HTTP/HTTPS **200**, disk **~3.9 GiB free** on `/`. Next candidate:
  cover HTTPS `www.<apex>` custom-domain certificates.
- **Loop 823 shipped:** fixed and live-verified the `www.`→apex plus
  `forceHttps` redirect interaction on a custom domain. `services/gateway/src/main.rs::www_redirect`
  now takes the gateway global HTTPS flag and consults the apex route's
  `force_https`, so plain HTTP `www.<apex>` redirects straight to
  `https://<apex><path>` instead of chaining an HTTP apex redirect; unit test
  `www_redirect_promotes_http_straight_to_https_when_apex_forces_https` (gateway
  **49** tests: 33 lib + 16 bin) covers apex force + global flag. Rebuilt the
  gateway Linux binary in Docker from Zot `stratus/rust:1.100-bookworm`, layered
  onto `gateway:linux`, imported into kind (`sha256:32e3de03…`), rolled the
  deployment, and restarted port-forwards detached. Live on kind with throwaway
  `loop823-www` (`php-laravel`, git-served `stock-laravel` commit
  `a64444455f92…`, external Postgres `loop823_php_www` / resource
  `loop823-www-db`, env `loop823-www-env`, custom domain `loop823.php.test`):
  deployment **369** succeeded (`manual-369`); cert-manager `stratus-ca`
  certificate Ready with SAN `DNS:loop823.php.test`, CA verified. Baseline
  (`force_https=false`): HTTP apex `/up` **200**, HTTPS apex `/up` **200** and
  `/fixture` healthy (`laravel=13.48.0 php=8.6.0 release=www-823 db_ok=true
  migrations=4`), HTTP `www.loop823.php.test` `/up?probe=1` **308**
  `http://loop823.php.test/up?probe=1`. With `force_https=true` (CR
  `forceHttps=true`): HTTP apex `/up?probe=1` **308**
  `https://loop823.php.test/up?probe=1`, HTTP `www.<apex>` `/up?probe=1`
  **308** `https://loop823.php.test/up?probe=1` (one hop to HTTPS),
  `/fixture` **308** `https://loop823.php.test/fixture`,
  `X-Forwarded-Proto: https` **200**, HTTPS `/up` **200** + `/fixture`
  healthy, and `curl -sL` from HTTP www ended **200** at
  `https://loop823.php.test/up?probe=1` with `num_redirects=1`. Disabling
  restored HTTP apex **200** and www **308** `http://loop823.php.test/up`.
  Cleanup: app delete **204**, DB dropped, Zot manifest **202** + directory
  removed (catalog `[siren, stratus/php, stratus/rust]`), node image
  `manual-369` removed, git daemon/temp files removed, gateway certificate
  keys back to the 13 baseline keys; gateway rolled by cert removal and
  port-forwards restarted. Final: 6 pods, 0 Jobs, apps `[siren]`, 4 certs,
  API health **200** (no-auth **401**), staging HTTP/HTTPS **200**, disk
  **~3.9 GiB free** on `/` (Docker VM **3.5 GiB**). Next candidate: run full
  `make ci` with SSD targets to confirm fmt/clippy/test parity after the
  gateway change (secondary: cover HTTPS `www.<apex>` custom-domain certs).
- **Loop 822 shipped:** live-verified per-environment `forceHttps` on a custom
  domain through the gateway (no source changes). Served `stock-laravel` from
  a local git daemon (commit `d66d46d0…`), attached external Postgres
  `loop822_php_https` (resource `loop822-https-db`), created app
  `loop822-https` / env `loop822-https-main` (`FIXTURE_RELEASE=force-https-822`,
  `APP_KEY` secret, 512Mi), added `loop822.php.test` before deploy.
  Deployment **367** succeeded (`manual-367`, digest
  `sha256:d98628ea…`), CR hosts
  `["loop822-https.siren.local","loop822.php.test"]`, `/fixture` healthy
  (Laravel 13.48.0 / PHP 8.6.0 / `db_ok` / migrations 4). Issued
  `loop822.php.test` via cert-manager `stratus-ca` (`POST
  /api/domains/loop822.php.test/certificate` 200, Certificate Ready, target
  Secret present, gateway keys written, gateway rolled and loaded 4
  per-domain certs; handshake SAN `DNS:loop822.php.test`, CA verify OK).
  Baseline HTTP/HTTPS **200**; `PATCH /api/environments/loop822-https-main
  {"force_https":true}` set CR `forceHttps=true`; plain HTTP `/up?probe=1`
  -> **308** `Location: https://loop822.php.test/up?probe=1`, `/fixture` ->
  **308** `https://loop822.php.test/fixture`, `X-Forwarded-Proto: https` ->
  **200**, HTTPS with CA -> **200** and `/fixture` unchanged, `curl -sL`
  followed one redirect to final **200** `https://loop822.php.test/up?probe=1`.
  `force_https:false` restored CR `false` and HTTP/HTTPS **200**. Cleanup:
  app 204 (no loop822 CRs/Deployments/pods/Secrets/Certificate CRs/target
  Secret/gateway keys), DB dropped, Zot manifest 202 + dir removed
  (catalog `[siren, stratus/php, stratus/rust]`), node `manual-367` removed,
  git daemon/temp removed, port-forwards restarted. Final: 6 pods, 0 Jobs,
  apps `[siren]`, 4 certs, gateway cert secret baseline, health 200 (no-auth
  401), staging HTTP/HTTPS 200, disk **~2.5 GiB free** on `/`. Tests
  unchanged (control plane 372, domain 64, client 5). Next candidate:
  live-verify and fix the `www.`→apex plus `forceHttps` redirect interaction
  on a custom domain so plain HTTP `www.<host>` goes straight to
  `https://<apex>` instead of chaining HTTP redirects.
- **Loop 821 shipped:** live-verified a PHP fixture custom domain with local-CA
  TLS (`stratus-ca`) and HTTPS routing through the gateway, and fixed two
  custom-domain certificate cleanup leaks found during the probe. Served
  `stock-laravel` from a local git daemon (commit `afdcc21b…`), attached
  external Postgres `loop821_php_domain`, created app `loop821-php-domain` /
  env `loop821-php-domain-main` (`FIXTURE_RELEASE=php-domain-821`, `APP_KEY`
  secret, 512Mi), and added `loop821.php.test` before deploying. Deployment
  **366** succeeded (`manual-366`), applied CR hosts
  `["loop821-php-domain.siren.local","loop821.php.test"]`, and served `/up`
  **200** + `/fixture` (Laravel 13.48.0 / PHP 8.6.0 / `php-domain-821` /
  `db_ok` / migrations 4) over HTTP and HTTPS. `POST
  /domains/loop821.php.test/certificate` issued via cert-manager `stratus-ca`
  in 2.2s (`stratus-cert-loop821-php-test` Ready); live TLS handshake carried
  SAN `DNS:loop821.php.test`, issuer `CN=Stratus Local CA`, verify OK, and
  curl failed without `--cacert` (exit 60); `/api/routes` and CLI `stratus
  routes` showed `tls.state: ok` / issuer `stratus-ca` / 89 days. Fixes:
  `certificates::remove` now deletes the cert-manager target Secret
  `stratus-cert-<hostname>` (it contains the leaf key and is left behind when
  the Certificate CR is deleted), and `applications::delete_cascade` now
  removes certificates for every environment domain before deleting the app
  (previously direct app deletion orphaned the Certificate CR, target Secret,
  and gateway leaf keys). Both proven live with throwaway
  `loop821-cert-cleanup` (domain delete) and `loop821-cascade` (direct app
  delete); control plane rebuilt via watchdog on the SSD target and restarted
  detached. Tests control plane **372** (+1 naming test; certificates 5/5),
  fmt clean. Cleanup: apps 204, DB dropped, Zot manifest 202 + dir removed
  (catalog `[siren, stratus/php, stratus/rust]`), node `manual-366` removed,
  git daemon/temp removed, gateway port-forwards restarted. Final: 6 pods, 0
  Jobs, apps `[siren]`, 4 certs, gateway cert secret baseline, health 200
  (no-auth 401), staging HTTP/HTTPS 200, disk **~2.5 GiB free** on `/`.
  Next candidate: live-verify environment `forceHttps` redirect on a custom
  domain through the gateway (HTTP redirect to HTTPS, HTTPS 200 with local-CA
  certificate).
- **Loop 820 shipped:** live-verified the PHP doctor repository-fact check for a
  missing `laravel/reverb` package via the local GitHub stub (closing the last
  loop-797 rule without live evidence; no source changes). Temporarily
  restarted the dev control plane with `STRATUS_GITHUB_API_URL` pointing at a
  stub (`octocat`, `acme/reverbless` without `laravel/reverb`, `acme/reverbful`
  with `laravel/reverb: ^1.0`), connected the organization GitHub token, and
  created throwaway `php-laravel` apps/envs with prebuilt `nginx:1.27-alpine`,
  `APP_KEY` secret, `APP_ENV=production`, `APP_DEBUG=false`,
  `FILESYSTEM_DISK=s3`, and `php artisan migrate --force` deploy command; then
  attached managed Reverb via `POST /environments/{env}/reverb` with unique
  hosts. API doctor: `loop820-reverbless-main` warnings 2/blockers 0 with
  `reverb_package_missing` (plus `secret_in_spec` from injected Reverb vars);
  `loop820-reverbful-main` warnings 1/blockers 0 with no
  `reverb_package_missing`; stub log showed the root listing + `composer.json`
  fetch per doctor call. CLI `stratus doctor` matched both and MCP stdio
  `environment_doctor` returned `reverb_package_missing` for the reverbless
  env. Cleanup: apps deleted 204 (no loop820 CRs/Deployments/pods/Secrets),
  GitHub disconnected (`connected:false`, default `api_url`), stub stopped and
  temp files removed, control plane restored/restarted detached on the 8.6 FPM
  launcher. Final: 6 default pods, 0 Jobs, apps `[siren]`, API health 200 (auth
  401/200), staging HTTP/HTTPS 200, disk **~3.2 GiB free** on `/`. Tests
  unchanged (control plane 371, domain 64, client 5). Next candidate: live-
  verify a PHP fixture custom domain with local-CA TLS (`stratus-ca`) and HTTPS
  routing through the gateway.
- **Loop 819 shipped:** live-verified the PHP 8.5 Octane stock fixture after
  the 8.6 default promotion (no source changes; docs updated). Temporarily
  pointed the dev control plane's `STRATUS_BUILD_BASE_IMAGE_PHP` at
  `stratus/php:8.5-octane-bookworm`, served `stock-laravel` from a local git
  daemon, attached external Postgres `loop819_php85_octane`, and created
  throwaway app `loop819-php85-octane` / env `loop819-php85-octane-main`
  (`PHP_VERSION=8.5`, `PHP_RUNTIME=octane`, `FIXTURE_RELEASE=php85-octane-819`,
  `APP_KEY` secret, 512Mi). Build plan showed
  `FROM host.docker.internal:5050/stratus/php:8.5-octane-bookworm`; deployment
  **365** succeeded in 36s (`manual-365`, digest `sha256:72cc40c6...`) with
  Composer (`laravel/framework v13.48.0`) and Node/Vite (`added 99 packages`,
  `vite v8.4.4`, `built in 313ms`). Pod ran PHP **8.5.13** ZTS with
  `mbstring`/`redis`, `.env` mode 600 uid 1000, entrypoint log
  `octane workers=5 (memory 512MB)` and `Server running`; `/up` HTTP/HTTPS
  **200**, `/` 200 (35,847 bytes), `/fixture` `laravel=13.48.0 php=8.5.13
  release=php85-octane-819 config_cached=true db_ok=true migrations=4
  horizon=true storage_writable=true`; status `ready=true` with captured
  `schedule_wake_times=["* * * * *"]`; doctor runtime `server=octane`,
  `octane_workers=5 (memory-derived)`, `php_version=8.5`. Cleanup: app 204,
  DB dropped, Zot manifest/dir removed (catalog `[siren, stratus/php,
  stratus/rust]`), node images removed, git daemon stopped, temp files
  removed, control plane restored to the 8.6 FPM override and restarted
  detached. Final: 6 default pods, 0 Jobs, apps `[siren]`, API health 200,
  staging HTTP/HTTPS 200, disk **~3.4 GiB free** on `/` (node overlay **~3.1
  GiB**). The 8.5/8.6 FPM/Octane stock-fixture matrix is complete. No Rust
  tests changed (control plane 371, domain 64, client 5). Next candidate:
  live-verify the PHP doctor repository-fact check for a missing
  `laravel/reverb` package via the local GitHub stub (unit-tested only in
  loop 797).
- **Loop 818 shipped:** docs-only regeneration of
  `docs/16-interface-reference.md` from the live OpenAPI/MCP/CLI surfaces:
  363 REST operations (added missing `GET /deployments`), 291 MCP tools,
  11 prompts, 14 static + 14 templated resources (documented dynamic
  application/environment/organization/approval URI templates), 264 OpenAPI
  component definitions (256 schemas; added `RuntimeSummary`, removed the
  stale flattened count), 307 CLI commands; refreshed resource descriptions,
  corrected `docs/17-environment-variables.md` total 215 -> 217, aligned
  docs/30 and docs/18 counts, and added loops 813-818 to
  `docs/19-verification-index.md`. Verified live: `GET /api/deployments`
  **200** (newest deployment 250), `/docs/openapi.yaml` **200** with 363
  operations and `GET /deployments`, MCP tools/prompts lists match, and
  `make docs-check` passes (5 tests, 53 pages, 54 links). No rebuild/restart.
  Final: 6 pods, 0 Jobs, apps `[siren]`, API health 200, staging HTTP/HTTPS
  200, disk **~4.2 GiB free** on `/`. Next candidate: live-verify PHP 8.5
  Octane stock fixture (`stratus/php:8.5-octane-bookworm`) after the 8.6
  default promotion (completes the 8.5/8.6 FPM/Octane matrix after loops
  809/817); secondary: refresh `docs/19-verification-index.md` (now current).
- **Loop 817 shipped:** live-verified PHP 8.5 still builds and deploys the
  committed `stock-laravel` fixture after the PHP 8.6 default promotion (no
  source changes; docs updated). Temporarily pointed the dev control plane's
  `STRATUS_BUILD_BASE_IMAGE_PHP` at `stratus/php:8.5-fpm-bookworm`, served
  `stock-laravel` from a local git daemon, attached external Postgres
  `loop817_php85`, and created throwaway app `loop817-php85` / env
  `loop817-php85-main` (`PHP_VERSION=8.5`, `FIXTURE_RELEASE=php85-817`,
  `APP_KEY` secret, 512Mi). Build plan showed `FROM
  host.docker.internal:5050/stratus/php:8.5-fpm-bookworm`; deployment **364**
  succeeded (`manual-364`, digest `sha256:44a4ac4e...`) with Composer
  `laravel/framework v13.48.0` and Node/Vite (`added 99 packages`, Vite
  8.4.4); pod ran PHP **8.5.13** (NTS), `.env` mode 600 uid 1000, `/up`
  HTTP/HTTPS **200**, `/fixture` `laravel=13.48.0 php=8.5.13
  release=php85-817 db_ok=true migrations=4 config_cached=true
  storage_writable=true`, status `ready=true` with captured
  `schedule_wake_times=["* * * * *"]`. Cleanup: app 204, DB dropped, Zot
  manifest/dir removed (catalog `[siren, stratus/php, stratus/rust]`), node
  `manual-364` + dangling images removed, git daemon stopped, temp files
  removed, control plane restored to the 8.6 FPM override and restarted
  detached. Final: 6 default pods, 0 Jobs, apps `[siren]`, API health 200,
  staging HTTP/HTTPS 200, disk **~4.0 GiB free** on `/` (node overlay
  **~3.9 GiB**). No Rust tests changed (control plane 371, domain 64, client
  5). Next candidate: regenerate `docs/16-interface-reference.md` (missing
  `GET /deployments`, still shows 362 operations instead of 363).
- **Loop 816 shipped:** refreshed the PHP runtime documentation surfaces for
  loops 808-815. `docs/30-support-matrix.md` now describes the PHP 8.6
  default, Composer-only/lockfile-aware Node gating, Octane/FPM live
  fixtures, gateway `waking` 5s wake proof, doctor image provenance, and
  `APP_KEY` `envFrom`/pending preflight, and updates agent interface counts
  (363 operations, 243 models / 362 methods, 307 CLI commands, 291 MCP tools,
  14 resources, 11 prompts). `docs/31-roadmap.md` updates the v0.3 PHP bullet
  through loop 815. `docs/18-release-notes.md` now has a Laravel PHP runtime
  v0.3 preview section covering phases 0-9 and follow-ups 791-815 alongside
  the existing agent-first fleet pass. `docs/37-laravel-php-runtime-plan.md`
  status and phase table include loops 809/810/811 and the loop-815
  `APP_KEY` extension. Docs-only change: no Rust rebuild or service restart;
  `make docs-check` passes. Live re-check: 6 default pods, 0 Jobs, apps
  `[siren]`, API health 200 with token, staging HTTP/HTTPS 200, disk
  **~2.8 GiB free** on `/`. Next candidate: verify PHP 8.5 still builds and
  deploys the stock fixture after the 8.6 default promotion; secondary:
  regenerate `docs/16-interface-reference.md` (it is missing `GET
  /deployments` and still shows 362 operations).
- **Loop 815 shipped:** PHP `APP_KEY` doctor/deploy checks now honor
  `envFrom` secrets and pending staged changes. `services/environments.rs` adds
  `env_from_secret_names`/`env_from_secret_keys` (organization, attached
  `<resource>-env`, then `<environment>-secrets`, matching operator order;
  `env_from_sources` reuses the names) and `build.rs` adds
  `php_app_key_available` shared by the PHP doctor and deploy preflight.
  `handlers/deploy.rs` and both doctor paths use `effective_env` with pending
  staged env edits and merged secret keys. Verified live on kind with
  throwaway PHP apps/envs: org-secret `APP_KEY` satisfied doctor and passed
  deploy preflight to commit validation; removing it blocked doctor and
  returned 422 missing-`APP_KEY`; attached-resource `probe-res-env` secret
  did the same add/remove cycle; pending staged `PATCH env` add satisfied
  both and discard restored the blocker; pending deletion of an inline
  `APP_KEY` made both report missing. Cleanup: all four apps deleted 204,
  org secret and `probe-res-env` removed, env CRs only `production`,
  `siren-pr-7`, `smoke`, `staging`; 6 pods, 0 Jobs, apps `[siren]`, API
  health 200, staging HTTP/HTTPS 200, disk **~2.8 GiB free** on `/`.
  Tests control plane **371** (+2), fmt/clippy `-D warnings` clean; release
  rebuilt via watchdog (70s, SSD target) and restarted detached. Next
  candidate: refresh the PHP runtime docs surfaces (docs/30 support matrix,
  docs/31 roadmap, docs/18 release notes, docs/37 phase table) for loops
  808-815; remaining v0.1 blockers are environment/decision-bound.
- **Loop 814 shipped:** PHP `php-laravel` deploys now return **422** before
  enqueueing when `APP_KEY` is absent from applied env and the environment
  Secret. `services/build.rs` gained `PHP_MISSING_APP_KEY_MESSAGE` +
  `resolve_php_app_key` (matching the PHP doctor's `missing_app_key`
  guidance; doctor reuses the constant); `handlers/deploy.rs` reads
  `<slug>-secrets` keys for PHP environments and includes the check with the
  existing PHP version/runtime/worker preflights. Verified live on kind with
  throwaway app `appkey-probe`: `appkey-probe-main` without `APP_KEY` -> 422
  with the doctor fix message and `deployments: []`; `PUT /variables
  {"APP_KEY": ...}` wrote the Secret and doctor dropped the blocker, then
  `POST /deploy {"commit":"HEAD"}` reached commit validation (422 hex SHA);
  deleting the Secret restored the 422 missing-key response; inline
  `env.APP_KEY` env also passed preflight. Cleanup: app delete 204, no probe
  CR/Secret/Deployment/pod left, 6 pods, 0 Jobs, apps `[siren]`, API health
  200, staging HTTP/HTTPS 200, disk **~2.8 GiB free** on `/`. Tests control
  plane **369** (+1), clippy/fmt clean, `test-php-image.py` passes; release
  rebuilt via watchdog (70s, SSD target) and restarted detached. Next
  candidate: extend the PHP `APP_KEY` doctor/deploy check to organization and
  attached-resource `envFrom` secrets (and pending staged changes) so shared
  secrets are not falsely rejected. Supersedes the loop-813 next candidate.
- **Loop 813 shipped:** PHP Node steps are script- and lockfile-aware
  (`crates/domain/src/build.rs` default PHP `build_commands` runs
  `if [ -f package.json ]; then if [ -f package-lock.json ]; then npm ci; fi;
  if node -e "const s=require('./package.json').scripts||{}; process.exit(s.build
  ? 0 : 1)"; then npm run build; fi; fi`), mirrored in `php-laravel.yaml`,
  Dockerfile snapshots, and `scripts/test-php-image.py`; added committed
  `deploy/images/php/fixtures/node-no-lock`. Verified live on kind with a
  local git daemon + external Postgres resources: Composer-only
  `loop813-composer` deployment **361** live (no Node step; `/up` HTTP+HTTPS
  200, `/env` db_ok/db_rows 1/config_cached true), lockfile-less
  `loop813-nolock` deployment **362** live (logged `fixture no-lock build ok`,
  no `npm ci`; `/up` 200), stock Node/Vite `loop813-stock` deployment **363**
  live (`added 99 packages`, `vite v8.4.4`, `built in 348ms`; `/fixture`
  Laravel 13.48.0/PHP 8.6.0/db_ok/migrations 4). Cleanup: apps 204,
  `loop813_*` DBs dropped, Zot repo dirs removed (catalog `[siren,
  stratus/php, stratus/rust]`), node images `manual-361/362/363` removed, git
  daemon stopped, temp dirs removed; final 6 pods, 0 Jobs, apps `[siren]`,
  API health 200, staging HTTP/HTTPS 200, disk **~2.6 GiB free** on `/`.
  Tests control plane **368**, domain **64**, `test-php-image.py` passes, fmt
  clean; control-plane release rebuilt via watchdog (77s, SSD target) and
  restarted detached. Next candidate: reject `php-laravel` deploys missing an
  `APP_KEY` env/secret with a clear fix (matching the PHP doctor) and verify
  live with throwaway envs. Supersedes the loop-812 next candidate.
- **Loop 812 shipped:** PHP build plan skips Node asset steps for
  Composer-only Laravel apps (`crates/domain/src/build.rs` default PHP
  `build_commands` now runs `if [ -f package.json ]; then npm ci && npm run
  build; fi`, snapshotted in `php-dockerfile*.txt` and mirrored in
  `php-laravel.yaml`/`docs/37`). Verified live on kind with the committed
  minimal `fixtures/laravel-app` (no `package.json`): deployment **359**
  succeeded in 28s on `stratus/php:8.6-fpm-bookworm`, `/up` HTTP+HTTPS 200,
  `/env` `db_ok=true`, `db_rows=1` (default migrate ran), `config_cached=true`,
  `.env` mode 600 uid 1000; build plan showed the gated command. Regression
  with the committed `stock-laravel` fixture (has `package.json`/lockfile):
  deployment **360** succeeded in 29s, logs showed `added 99 packages`,
  `vite v8.4.4`, `built in 358ms`, `/up` HTTP+HTTPS 200 and `/fixture`
  Laravel 13.48.0/PHP 8.6.0/release `gate-v1`/`db_ok=true`/migrations 4.
  Cleanup: both apps deleted 204, `fixture_minimal` and `stock_gate_php`
  dropped, Zot manifests removed (catalog `[siren, stratus/php, stratus/rust]`),
  node images removed, git daemons stopped, temp dirs/files removed; final
  6 pods, 0 Jobs, apps `[siren]`, API health 200, staging HTTP/HTTPS 200, disk
  **~3.3 GiB free** on `/`. Tests control plane **368** (+1 gate test), domain
  64, `test-php-image.py` passes, fmt clean; control-plane release rebuilt via
  watchdog (74s, SSD target) and restarted detached. Note: a bare
  `curl http://127.0.0.1:18084/` maps to the `127.0.0.1` route (production);
  use `Host: staging.siren.local` for staging checks so production stays
  asleep. Next candidate: make the PHP build plan's Node steps script- and
  lockfile-aware (`npm ci` only with a lockfile, `npm run build` only when
  `scripts.build` exists) and verify both Composer-only and Node fixtures live.
- **Loop 811 shipped:** reconciled the doctor `prebuilt_deploy_command`
  warning and runtime summary for git-built environments. `doctor::image_is_prebuilt`
  treats an image as prebuilt only when the matching newest deployment digest is
  `prebuilt` (or no matching deployment exists); `environments.rs::
  spec_image_is_prebuilt` resolves it from the environment's deployments and
  feeds both doctor facts and `runtime_summary` (whose `prebuilt` flag is now
  explicit). Live on kind with throwaway `doctor-probe` (`php-laravel`,
  git-served `stock-laravel`, external Postgres `doctor_probe`, deployment
  **358** succeeded, digest `sha256:13c3718a…`, `/up` HTTP/HTTPS 200): git-built
  env `doctor-probe-main` reported only `local_filesystem` warning (no
  `prebuilt_deploy_command`) and runtime `deploy_command: php artisan migrate
  --force`; prebuilt env `doctor-probe-prebuilt` still reported
  `prebuilt_deploy_command` and `deploy_command: null`; CLI doctor matched.
  Cleanup: app 204, `doctor_probe` dropped, Zot manifest 202 (catalog
  `[siren, stratus/php, stratus/rust]`), node `manual-358` removed, git daemon
  stopped, temp dirs removed; 6 pods, 0 Jobs, apps `[siren]`, API health 200,
  staging HTTP/HTTPS 200, disk **~3.1 GiB free** on `/`. Tests control plane
  **367** (+1 doctor provenance test; targeted 16 doctor + 5 runtime summary
  pass), fmt clean; control-plane release rebuilt via watchdog (129s on SSD)
  and restarted detached. Note discovered live: `laravel-app` minimal fixture
  has no `package.json`/`package-lock.json`, so the PHP build plan's
  unconditional `npm ci && npm run build` fails; next candidate is conditional
  Node build steps. Next candidate: make the PHP build plan skip
  `npm ci`/`npm run build` when `package.json`/`package-lock.json` are absent
  so Composer-only Laravel apps (including `fixtures/laravel-app`) build, then
  verify `fixtures/laravel-app` live.
- **Loop 810 shipped:** rebuilt and rolled the dev gateway image with the
  loop-786 `waking` fix, then proved `sleepTimeoutSeconds: 5` scale-to-zero
  wake on both PHP 8.6 stock fixtures. Built `stratus-gateway` release (37s)
  in Docker from Zot `127.0.0.1:5050/stratus/rust:1.100-bookworm`, layered it
  onto `gateway:linux` and imported into kind (`sha256:d56b3377…`, replacing
  `sha256:56d4c745…`), restarted the 18084/18443 port-forwards. Throwaway app
  `php86-wake` (fixture served by local git daemon, external Postgres
  `php86_wake_stock`) with `PHP_RUNTIME=octane` env `php86-wake-env`: deployment
  **355** succeeded, `/up` HTTP/HTTPS 200, `/fixture` php 8.6.0/wake-86/db_ok;
  PATCH `scale_to_zero=true`, `sleep_timeout_seconds=5`, `replicas=0` left 0
  pods, then after 7s idle the first gateway `/up` returned **200 in 12.17s**
  (1/1 Running, replicas 1) with post-wake `/fixture` still wake-86. Restored
  the FPM override and repeated with `php86-wake-fpm-env` (`PHP_RUNTIME=fpm`):
  deployment **356** succeeded, `/fixture` wake-86-fpm, same 5s cycle woke on
  first `/up` in **13.17s**. No source change; gateway tests pass (**48**,
  including `idle_scale_down_skips_a_waking_host_and_starts_after_wake`).
  Cleanup: app 204 (envs/DB/pods/secrets/scheduler gone), `php86_wake_stock`
  dropped, Zot `php86-wake` manifests 202 + registry dir removed (catalog
  `[siren, stratus/php, stratus/rust]`), node manual-355/356 images removed,
  git daemon stopped, temp dirs/host Docker build images pruned, control plane
  restored/restarted with the FPM script. Final: 6 pods, 0 Jobs, apps
  `[siren]`, API health 200, staging HTTP/HTTPS 200, disk **~3.3 GiB free** on
  `/`. Next candidate: reconcile the doctor `prebuilt_deploy_command` warning
  for git-built environments (`spec.image` is set after a deploy while
  `deployCommand` is implicit).
- **Loop 809 shipped:** Octane/FrankenPHP fixture live on the PHP 8.6 default
  (follow-up to loop 801/808). Served the committed `stock-laravel` fixture
  (`9bfde5f`) from a local git daemon, temporarily restarted the dev control
  plane with `STRATUS_BUILD_BASE_IMAGE_PHP=host.docker.internal:5050/stratus/php:8.6-octane-bookworm`,
  and created throwaway `php86-octane` / `php86-octane-env` with
  `PHP_RUNTIME=octane`, default `PHP_VERSION` (8.6), `FIXTURE_RELEASE=octane-86`
  and external Postgres `php86-octane-db` (`php86_octane_stock`). Deployment
  **353 succeeded** (47s) from `stratus/php:8.6-octane-bookworm`; pod PHP
  `8.6.0 (ZTS)` with `mbstring`/`redis`, log `octane workers=5 (memory 512MB)`,
  `/up` HTTP+HTTPS **200**, `/` 200 (35,791 bytes), `/fixture`
  `laravel 13.48.0` / `php 8.6.0` / `release octane-86` / `db_ok true` /
  `migrations 4` / `config_cached true` / `storage_writable true`; doctor
  0 blockers / 2 warnings (`local_filesystem`, `prebuilt_deploy_command`) /
  4 info checks (`php_octane_runtime` included). Scale-to-zero with
  `sleepTimeoutSeconds: 30` and 32s idle woke on first gateway `/up` in **12s**
  (HTTP+HTTPS 200, `/fixture` still 8.6.0/octane-86). Notes: first container
  start exited 1 with `No space left on device` writing Octane's state file
  while the in-cluster build temporarily filled the node (kubelet restart
  succeeded); `sleepTimeoutSeconds: 5` wake failed 503 after 60s because the
  running dev `gateway:linux` image predates the loop-786 `waking`-set fix and
  scales the env back to 0 before the 10s readiness delay/5s minReadySeconds
  (source fix tested; rebuild the gateway image before relying on short
  timeouts). Cleanup: app delete **204**, `php86_octane_stock` dropped, Zot
  `php86-octane` manifest/dir removed, node image removed, git daemon stopped,
  temp dir removed, control plane restored/restarted with the original script.
  Final: 6 default pods, 0 Jobs, apps `[siren]`, API health 200, staging
  HTTP/HTTPS 200, Zot catalog `[siren, stratus/php, stratus/rust]`, disk
  **~3.8 GiB free** on `/`. Tests: no Rust changes; `scripts/test-php-image.py`
  passes. Next candidate: rebuild/import the dev gateway image with the
  loop-786 `waking` fix and re-verify short-timeout (`sleepTimeoutSeconds: 5`)
  Octane scale-to-zero wake; secondary candidate: reconcile the doctor
  `prebuilt_deploy_command` warning for git-built environments (currently
  warns after any deploy because spec.image is set but deployCommand is
  implicit).
- **Loop 808 shipped:** PHP 8.6 stock Laravel fixture + default promotion
  (docs/37 §7 item 1 follow-up / §9 decision). PHP 8.6 FPM and Octane
  Dockerfiles handle official `php:8.6` images without PEAR/PECL/`mbstring`
  (install `libonig-dev`, compile `mbstring` when missing, build `phpredis`
  6.4.0RC3 from source when `pecl` is absent); Zot serves
  `stratus/php:{8.6-fpm-bookworm,8.6-octane-bookworm}`. Promoted PHP 8.6 to
  the default in `php-laravel.yaml`, control-plane `DEFAULT_PHP_VERSION`/
  `resolve_php_version`, domain `BuildSpec::for_runtime`, Dockerfile defaults,
  and `expected-images.json` (8.5 remains supported/tested). Live on kind with
  throwaway `php86-stock` / `php86-env` and external Postgres `php86_stock`:
  deployment **352 succeeded** with `manual-352`, pod PHP 8.6.0 (ZTS) with
  `mbstring`/`redis`, `/up` HTTP+HTTPS 200, `/fixture` Laravel 13.48 /
  `php 8.6.0` / `db_ok true` / migrations 4 / `config_cached true` /
  `storage_writable true` / scheduler events, scheduler Jobs complete. Fixed
  deploy retry after a failed rollout: `services/deployment.rs::rollout_failed`
  ignores stale `ProgressDeadlineExceeded` conditions older than the current
  wait (unit test). Recovery from the aborted loop-8 run: restarted OrbStack,
  port-forwards, operator, and control plane (release rebuilt via watchdog
  176s on SSD target); cleaned `php86` app/DB/Zot manifests/node images/git
  daemon/build secret+configmaps. Final: 6 default pods, 0 Jobs, apps
  `[siren]`, API health 200, staging HTTP/HTTPS 200, Zot catalog
  `[siren, stratus/php, stratus/rust]`, disk **~4.4 GiB free** on `/`.
  Tests control plane **366** (+1), domain 64, `scripts/test-php-image.py`
  passes; full `make ci` passed end to end. Next candidate: live-verify the
  Laravel Octane/FrankenPHP fixture on the new PHP 8.6 default
  (`stratus/php:8.6-octane-bookworm`).
- **Loop 807 shipped:** restored generated-client and `make ci` parity. Ran
  `python3 packages/api-client/generate-rust.py` + `cargo fmt`; the committed
  `packages/api-client/rust/src/lib.rs` dropped the stale `#[serde(default)]`
  on `BuildPlan.root_directory` (362 methods / 243 models; 5 client tests
  pass). `make ci` then caught formatting drift from loops 800/802/806 in
  `apps/control-plane/src/http/handlers/queues.rs`,
  `apps/control-plane/src/services/queue_redis.rs`,
  `services/operator/src/reconciler.rs`, and
  `services/operator/src/resources.rs`; normalized with `cargo fmt` (no
  behavior change). Verified with
  `STRATUS_CI_SKIP_DISK_CHECK=1 STRATUS_CI_TARGET=/Volumes/PortableSSD/stratus-ci-target make ci`
  -> **All CI checks passed** (domain 64, client 5, gateway 48, secrets 10,
  control plane 365, operator 36, Terraform provider, SBOM/secret scan, docs
  site, shell/YAML checks). Live re-check: API health 200 with token, staging
  HTTP/HTTPS 200, 6 default pods, 0 Jobs, apps `[siren]`, disk **~3.0 GiB
  free** on `/`; no test resources created and no control-plane/operator
  rebuild needed because only client generation and formatting changed. Next
  candidate: run the committed `stock-laravel` fixture on PHP 8.6 (build/load
  `stratus/php:8.6-fpm-bookworm`), then promote PHP 8.6 to the default runtime
  spec version if the fixture passes (docs/37 §9 decision).
- **Loop 806 shipped:** queue depth/purge/autoscale route through the
  environment's attached Redis. `services/queue_redis.rs` resolves the
  effective `REDIS_URL` (explicit env first, then attached resource/env
  secrets) before falling back to `STRATUS_QUEUE_REDIS_URL`, and runs
  `redis-cli` inside the matching running pod (service FQDN stripped with
  `pod_host`), falling back to a direct connection for external Redis.
  `autoscale::queue_depth` and `handlers/queues.rs::purge_queue` share the
  helper; 3 unit tests cover precedence and counter parsing. Verified live on
  kind with throwaway `queue-probe` / `queue-probe-cache` / `queue-probe-main`
  / `queue-probe-workers` while the dev control plane still had
  `STRATUS_QUEUE_REDIS_URL` on the `stratus-valkey` port-forward: 45 jobs pushed
  into the managed cache pod returned `GET /api/queues/queue-probe-workers/depth`
  **45** in 88ms (stratus-valkey had 0); dry/real `POST /api/queues/autoscale`
  reported depth 45 and scaled desiredWorkers 4->3, `POST .../purge` returned
  `{"purged":45}` and managed `LLEN` 0, then real autoscale scaled 3->1.
  Cleanup: `DELETE /api/applications/queue-probe` 204 removed all CRs/pods/secret
  and `<cache>-env`; 0 Jobs, only `siren` app, API health 200, staging
  HTTP/HTTPS 200, 6 default pods, disk **~3.6 GiB free** on `/`. Tests control
  plane **365** (+3); fmt/clippy clean; control-plane release rebuilt via
  watchdog (85s) and restarted detached. Next candidate: regenerate the
  committed Rust client so `generate-rust.py` matches (`root_directory`
  `serde(default)` drift) and rerun `make ci`.
- **Loop 805 shipped:** Laravel PHP Horizon against a bundled managed `Cache`
  resource (docs/37 §7 item 3 follow-up). Created operator-managed cache
  `horizon-managed-cache` (`POST /api/applications/horizon-managed/caches`),
  verified the operator created Deployment/Service/PVC/Secret and that the
  `<cache>-env` Secret carries `REDIS_URL` plus `REDIS_HOST`/`REDIS_PORT`/
  `REDIS_DB`/`REDIS_CACHE_DB`; attached it to `horizon-managed-main` with an
  external Postgres database, git-built the committed stock Laravel fixture
  (`8c838d8`) as deployment 284, and verified the pod env had all aliases,
  `/up` HTTP+HTTPS 200, `/fixture` `queue_connection=redis`/`horizon=true`,
  and the `["php","artisan","horizon"]` queue worker processed
  `managed-job`; a failing job appeared in `GET .../failed-jobs` and retried
  after the fix (`managed-fail-retried`, `.24s`). Found and fixed a
  managed-resource path bug: `failed_jobs::push_redis`/`pod_for` matched
  pods by the full URL host, so operator-managed FQDNs
  (`<name>.<ns>.svc.cluster.local`) never matched `<name>-...` pods and retry
  fell back to a direct host connection that timed out (503); added
  `pod_host` to strip the service domain (unit test) and used it for both DB
  and Redis pod lookups. With the host dev `STRATUS_QUEUE_REDIS_URL` pointed
  at a port-forward of the managed cache (temporary, restored after), a
  60-job backlog showed depth 58 matching managed `LLEN` 58, dry/real
  autoscale scaled 1->3, drained to 0, and real autoscale scaled 3->1;
  cache stats API reported 111 keys/1.83M. Cleanup: app 204 removed
  env/queue/db/cache CRs, Deployments, Pods, PVC and Service, `<cache>-env`
  Secret gone, database `horizon_managed_php` dropped, Zot `horizon-managed`
  manifest/dir removed (catalog `[siren, stratus/php, stratus/rust]`), node
  `manual-284` image removed, git daemon/port-forward stopped, temp files
  removed; 6 pods, 0 Jobs, apps `[siren]`, API health 200, staging HTTP/HTTPS
  200, disk **~3.4 GiB free** on `/`. Tests control plane **362** (+1);
  fmt clean; target test 4 passed; control-plane release rebuilt via watchdog
  (78s) and restarted detached. Next candidate: route managed-Cache queue
  depth/purge/autoscale through the cache pod and prefer the environment's
  attached `REDIS_URL` over `STRATUS_QUEUE_REDIS_URL` (host-run dev no longer
  needs to point the override at a throwaway port-forward; production already
  resolves the secret URL in-cluster).
- **Loop 804 shipped:** environment variable merge semantics. `PUT
  /environments/{environment}/variables` (and `import_variables`) now stages
  only the supplied keys (`merge_variable_changes`) so existing applied
  variables survive, matching its OpenAPI/CLI/MCP contract; `stratus env-update
  --env` sends variables through that merge endpoint instead of the
  replace-semantics PATCH `env` field, while PATCH `env` remains deletion-aware
  for API/Terraform callers (OpenAPI description added; PATCH `secrets` merges
  into the environment Secret as before). Verified live on kind with throwaway
  `varmerge-probe` / `varmerge-env` (initial `KEEP_ONE`/`KEEP_TWO`): `env-update
  --env NEW=three` staged only `{"NEW":"three"}` with `effective` keeping both
  existing keys; `env-update --secret SECRET_ONE=alpha` plus a second
  `--secret SECRET_TWO=beta` left both keys in `varmerge-env-secrets`;
  `env-set SET_ONE=1` kept both existing keys and added `SET_ONE` to pending.
  Cleanup: app delete 204 removed env CR/Secret; 6 pods, 0 Jobs, apps `[siren]`,
  API health 200, staging HTTP/HTTPS 200, disk **~3.5 GiB free** on `/`.
  Tests control plane **361** (+1); fmt normalized pre-existing 120-column
  formatting drift in control-plane files; clippy `-D warnings` clean;
  control-plane and CLI release binaries rebuilt via watchdog (75s/25s) and
  restarted detached. Next candidate: Laravel PHP Horizon against a bundled
  managed `Cache` resource (resource-secret `REDIS_URL`/`REDIS_*` aliases through
  the operator-managed cache path; docs/37 §7 item 3 follow-up).
- **Loop 803 shipped:** Laravel PHP Horizon fixture against external Valkey
  (docs/37 §7 item 3). Added `laravel/horizon` `^5.47` (lock v5.52.0) and
  published `config/horizon.php` to `deploy/images/php/fixtures/stock-laravel`
  (`connection: redis`, `HORIZON_MAX_PROCESSES` default 1, `minProcesses: 1`),
  plus `FailFixtureEvent` (fails once, succeeds on retry), `fixture:queue
  --count/--sleep`, and `/fixture` `queue_connection`/`failed_jobs`/`horizon`
  fields; snapshot checks extended in `scripts/test-php-image.py`. Found and
  fixed two control-plane gaps live: environment variables injected from
  attached `<resource>-env` secrets were ignored by failed jobs and queue
  depth/purge/autoscale (now shared `env_from_sources`/`environment_variable`
  with pod precedence), and Laravel PHP Redis queue keys carry Laravel's
  `<slug(APP_NAME)>-database-` prefix and use `queues:name` standalone (depth
  sums candidates, purge clears all, failed-job retry picks the runtime key
  convention). Verified live on kind with a git-served fixture
  (`020679a`), external Postgres `horizon_php`, external Valkey db 0, env
  `horizon-main` (`QUEUE_CONNECTION=redis`, `HORIZON_MAX_PROCESSES=1`):
  deploy 283 succeeded, `/up` HTTP+HTTPS 200, `/fixture` horizon=true;
  queue `horizon-workers` (`command: ["php","artisan","horizon"]`, 1..3) ran
  Horizon (`Horizon started successfully`), processed `horizon-job`; failing
  job surfaced through `GET /failed-jobs` (API + CLI) and `POST retry`
  re-queued it to `<prefix>queues:default` -> `horizon-retry2-retried`;
  depth endpoint returned 58 on a 60-job backlog, autoscale 1->3 (3 ready
  pods) then drained to 0 and scaled 3->1. Cleanup: app 204, DB dropped,
  Valkey keys 0, rollout/Zot/node image/temp git removed, 6 pods, 0 Jobs,
  apps `[siren]`, API 200, staging HTTP/HTTPS 200, disk **~3.3 GiB free** on
  `/`. Tests control plane **360** (+2), php-image 1 extended; fmt clean;
  control-plane release rebuilt via watchdog (87s) and restarted detached.
  Next candidate: CLI `env-update --env`/`--secret` help says "merge" while
  PATCH `env`/`secrets` replace the applied map; make the CLI merge with the
  environment's current variables/secrets or correct the help/docs.
- **Loop 802 shipped:** Laravel PHP stock fixture preview acceptance
  (docs/37 §7 item 5). Live on kind with the committed `stock-laravel`
  fixture served by a local git daemon (`main` `1c3b49b`, `preview-branch`
  `88c81ee` with a route marker), external Postgres `stock_preview_php`,
  throwaway app `stock-preview` + env `stock-preview-main` (`resources:
  [stock-preview-db]`, 512Mi, `FIXTURE_RELEASE=main-v1`, `APP_KEY` as an
  environment secret): deploy 280 succeeded (`manual-280`), `/up` HTTP+HTTPS
  200, `/fixture` stock Laravel 13.48/PHP 8.5.13/db_ok/migrations 4, pod
  `.env` mode 0600 uid 1000. Preview PR 1 (`database_branch=true`,
  `preview-branch`, `FIXTURE_RELEASE=preview-pr-1`) copied the base DB
  `main-seed` row, deploy 281 succeeded from commit `88c81ee` as an isolated
  image (`manual-281`), preview `/up` HTTP+HTTPS 200 and `/fixture` reported
  `branch_marker=preview-branch`, `events=[main-seed]`; a preview-only row
  stayed out of the main DB; `POST /api/previews/84/database/refresh` created
  `stock_preview_php_pr_1_1797512624683`, copied `main-seed`/`main-seed-2`,
  dropped the old branch, updated Preview + derived env, and rolled the pod
  to the new branch; `DELETE /api/previews/84` dropped the branch DB,
  removed Preview/derived env/pod, and the preview host returned 404. Found
  and fixed a preview gap: derived preview environments reference
  `<preview>-secrets`, so base environment secrets (`APP_KEY`) were not
  inherited. `services/operator/src/reconciler.rs` now syncs `<base>-secrets`
  into `<preview>-secrets` with annotation
  `stratus.dev/preview-inherited-keys`, preserves preview-specific keys,
  follows base rotation/removal on reconcile, and ownership GCs the secret
  with the Preview; `resources.rs::merge_preview_secrets` has two unit tests.
  Verified live with PR 2: base env `APP_KEY` secret (org secret removed) ->
  derived secret inherited `APP_KEY`, deploy 282 worked with the inherited
  key, rotating the base `APP_KEY` updated the preview secret in 33s, and
  deleting PR 2 GC'd the secret. Cleanup: app 204, `stock_preview_php`
  dropped, branch/drop Jobs deleted, Zot `stock-preview` manifests/dir
  removed (catalog `[siren, stratus/php, stratus/rust]`), node
  `stock-preview` images removed, git daemon stopped, temp dirs and org
  `APP_KEY` removed; 6 pods, 0 Jobs, apps `[siren]`, API health 200, staging
  HTTP/HTTPS 200, disk **~3.3 GiB free** on `/`. Tests operator **36** (+2);
  fmt/clippy clean; operator release rebuilt via watchdog (11.7s) and
  restarted detached. Next candidate: Laravel + Horizon + managed Redis
  queue fixture (docs/37 §7 item 3); optional tiny CLI fix: `env-update --env`
  help says "merge" while PATCH `env` replaces the applied map.
- **Loop 801 shipped:** Laravel PHP Octane fixture on the stock Laravel 13
  app (docs/37 §7 item 2). Added `laravel/octane` `^2.28` (lock v2.28.0), the
  published `config/octane.php`, and `public/frankenphp-worker.php` to
  `deploy/images/php/fixtures/stock-laravel`, with snapshot checks in
  `scripts/test-php-image.py`. Verified live on kind with a git-served fixture
  (`git://host.docker.internal:9418/stock-octane.git`, commit `b48004f`),
  external Postgres `php-octane-db` (`octane_php` on `stratus-postgres`), and
  throwaway `php-octane` / `php-octane-env` (512Mi, `PHP_RUNTIME=octane`,
  `PHP_VERSION=8.5`; control plane temporarily restarted with the Octane
  base-image override, then restored): deploy 277 succeeded in 49s, pod log
  `octane workers=5 (memory 512MB)` + `Server running`, `/up` HTTP+HTTPS 200,
  `/` 200 35,777 bytes, `/fixture` laravel 13.48.0/php 8.5.13/db_ok/migrations
  4/config_cached, doctor runtime `server=octane workers=5 memory-derived`;
  deploy 279 with `OCTANE_WORKERS=7` logged `workers=7 (override)` and
  doctor reported workers 7 (`override`) with 250/250 `/up` samples 200
  across the rollout (zero downtime); with `scaleToZero`, `replicas: 0`,
  `sleepTimeoutSeconds: 5` and 0 pods, the first `/up` woke the environment in
  **12.12s** (HTTP+HTTPS 200, replicas 1). Gotchas: `PATCH /environments/{env}`
  with `env` replaces the applied env (omitted keys staged as removals; CLI
  `env-update --env` help says "merge" but behaves this way) -- include
  `PHP_RUNTIME`/`PHP_VERSION` when updating Octane env vars; without
  `PHP_RUNTIME=octane` the generated Dockerfile sets `PHP_RUNTIME=fpm` and an
  Octane base image fails on the missing FPM pool template (deploy 278
  cancelled, rolled back). Gateway wake requires idle time >=
  `sleepTimeoutSeconds` (so manual `replicas: 0` wake probes need a short
  timeout plus idle wait). Cleanup: app 204 (CRs/secrets/pods/CronJob gone),
  `octane_php` dropped, Zot `php-octane` manifests/dir removed (catalog
  `[siren, stratus/php, stratus/rust]`), node `php-octane` images removed, git
  daemon stopped, temp dirs removed; 6 pods, 0 Jobs, apps `[siren]`, API 200,
  staging HTTP/HTTPS 200, disk **~3.9 GiB free** on `/`. Tests php-image 1
  extended (no Rust changes); fmt clean. Next candidate: stock fixture preview
  branch/preview env/cleanup acceptance (docs/37 §7 item 5).
- **Loop 800 shipped:** Laravel PHP stock Laravel 13 fixture (docs/37 §7
  item 1). Added committed `deploy/images/php/fixtures/stock-laravel`: the
  real Laravel `laravel/laravel` 13.48 skeleton with `composer.lock`,
  `package-lock.json`, upstream migrations, an additive `fixture_events`
  migration, a `/fixture` JSON route, a queued `RecordFixtureEvent` job with
  `fixture:queue`, and a scheduled `fixture:event scheduler` task
  (`schedule:list` shows `* * * * *`); snapshot checks added to
  `scripts/test-php-image.py`. Found and fixed an operator bug exposed by the
  fixture: `scheduler_cronjob_for` used the placeholder
  `stratus/<app>:<branch>` image before the first deploy, so the CronJob
  spawned an ImagePullBackOff Job whose `Forbid` concurrency permanently
  blocked later runs; `resources::scheduler_active` now requires a non-empty
  `spec.image` and the reconciler deletes/skips the CronJob until one exists
  (unit test `scheduler_waits_for_a_deployed_image`). Verified live on kind
  with the fixture served by a local git daemon
  (`git://host.docker.internal:9418/stock-laravel.git`, commit `b48ebff`),
  external Postgres `php-stock-db` (`stock_php` on `stratus-postgres`),
  throwaway app `php-stock` + env `php-stock-env` (`scheduler: true`,
  `FIXTURE_RELEASE=v1`, `APP_KEY` secret, 512Mi):
  deploy 274 succeeded (31s) from the in-cluster BuildKit Job (Composer +
  `npm ci` + `vite build`), migration audit output showed all 4 real Laravel
  migrations, `/up` HTTP+HTTPS 200, `/` Vite-rendered welcome 200 (35,777
  bytes), `/fixture` reported `laravel=13.48.0 php=8.5.13 release=v1
  app_env=production app_debug=false config_cached=true db_ok=true
  migrations=4 storage_writable=true`; CR captured `scheduleWakeTimes:
  ["* * * * *"]` with `schedule_next_wake_at` exposed; queue
  `php-stock-q` ran `php artisan queue:work --queue=default` and processed
  `fixture:queue --name queue-job` (`RecordFixtureEvent ... DONE`); scheduler
  API run and the per-minute CronJob both ran `php artisan schedule:run`
  (`fixture:event scheduler`); `/fixture` events became
  `["scheduler","queue-job",...]`; after the operator fix a pre-deploy
  scheduler env had no CronJob, and deleting/reconciling recreated the
  CronJob with `manual-274` whose next Job completed (`artisan
  fixture:event scheduler DONE`); redeploy 275 (commit `d966e42`,
  `FIXTURE_RELEASE=v2`) held 77/77 `/up` samples at 200 and served
  `release=v2`; rollback 276 restored `manual-274` and `release=v1` with
  `/up` HTTP+HTTPS 200. Cleanup: app 204 (pods/CR/Deployments/CronJob/Job/
  queue gone), `stock_php` dropped, Zot `php-stock` manifests deleted
  (catalog `[siren, stratus/php, stratus/rust]`), node images removed, git
  daemon stopped, temp dirs removed, Docker `composer:2`/`node:22-bookworm-slim`
  removed; 6 pods, 0 Jobs, apps `[siren]`, API 200, staging HTTP/HTTPS 200,
  disk **~3.8 GiB free** on `/`. Tests operator **34** (+1), php-image 1
  extended; fmt clean; operator release rebuilt via watchdog (12s) and
  restarted detached. Next candidate: Laravel + Octane (FrankenPHP/Caddy)
  fixture on the stock app (docs/37 §7 item 2; build/load
  `stratus/php:8.5-octane-bookworm` into Zot first, or fall back to the stock
  fixture preview branch/preview env/cleanup if disk cannot pull FrankenPHP).
- **Loop 799 shipped:** Laravel PHP private npm authentication live proof
  (docs/37 §7 item 7). The generated `npm_token` snippet writes the user
  npmrc for the repository's effective npm registry (`npm config get
  registry`, honoring a committed `.npmrc`; fallback `registry.npmjs.org`),
  and generated PHP build command chains end with `|| exit 1` so a failed
  non-last install command can no longer be masked by cleanup steps (found by
  the live probe: pre-fix deploy 270 produced a succeeded image without
  `node_modules`). Added committed fixture
  `deploy/images/php/fixtures/private-npm` (`.npmrc` pointing at
  `http://host.docker.internal:8766/`, lockfile pinning
  `@acme/private-ui@1.0.0`, `npm run build` marker) and snapshot checks in
  `scripts/test-php-image.py`. Verified live on kind with a local git daemon,
  a token-checking npm registry stub, and throwaway `php-private-npm` /
  `php-private-npm-env`: deploy 271 without auth failed with `npm E401 401
  Unauthorized` (stub logged `auth=missing 401`); PATCH staged `NPM_TOKEN`;
  deploy 272 built with stub logged `auth=ok 200` (`added 1 package`, `fixture
  npm build ok`); deploy 273 succeeded (`manual-273`), `/up` HTTP/HTTPS 200,
  pod `require('@acme/private-ui').message` returned `private-npm-ok`,
  `/tmp/stratus-npmrc` cleaned; deployment logs token hits 0 (API and DB
  position 0), Zot scan across 49 layers / 311,953,979 bytes + config had
  `token_hits=0`, no `NPM_TOKEN` in config env, private package files present.
  Cleanup: app 204, `private_npm` DB dropped, Zot `php-private-npm`
  manifests/dir removed (catalog `[siren, stratus/php, stratus/rust]`), node
  digests + `moby/buildkit` removed, stub/git daemon stopped, temp dirs
  removed; 6 pods, 0 Jobs, apps `[siren]`, staging HTTP/HTTPS 200, disk
  **~4.8 GiB free**. Tests domain **64** unchanged, control plane **358**
  pass, php-image 1 extended; fmt clean; control plane release rebuilt via
  watchdog (87s) and restarted detached. Next candidate: Laravel PHP stock
  Laravel app fixture (docs/37 §7 item 1) — add a committed real-framework
  Laravel skeleton fixture and build/deploy it live on kind (fall back to the
  `laravel/reverb` doctor repository-fact live proof if Packagist is
  unreachable).
- **Loop 798 shipped:** Laravel PHP private Composer authentication live proof
  (docs/37 §7 item 7). `services/build.rs::build_secret_values` resolves
  declared secret ids (`composer_auth` <- `COMPOSER_AUTH`, `npm_token` <-
  `NPM_TOKEN`) from the effective environment view (applied CR env plus staged
  pending env, so staged variables reach the release that applies them);
  values never enter `BuildPlan`/Dockerfile/build `.env`.
  `services/build_job.rs` creates a short-lived `<job>-secrets` Kubernetes
  Secret, mounts it read-only at `/run/stratus-secrets` (mode 0440), passes
  `buildctl --secret id=...,src=...` for each declared id, deletes the Secret
  with the Job, and redacts raw and JSON-leaf secret values from build
  logs/failure reasons. Added committed fixture
  `deploy/images/php/fixtures/private-composer` (`acme/private-lib` from a
  token-protected repository) and snapshot checks in
  `scripts/test-php-image.py`. Verified live on kind with a local git daemon,
  the fixture app/env, and a token-checking Composer repository stub:
  deploy 265/266 without auth failed at Composer (`HTTP 401`, stub logged
  `auth=missing`); PATCH staged `COMPOSER_AUTH`; deploy 269 succeeded
  (`host.docker.internal:5050/php-private:manual-269`, stub logged
  `packages.json auth=ok 200` + `dist/...zip auth=ok 200`), `/up` HTTP/HTTPS
  200, pod autoload returned `private-lib-ok`, Zot image scan across 49 layers
  found `token_hits=0` and no `COMPOSER_AUTH` in image config env, deployment
  logs (14,647 bytes) and DB logs had token position 0, private package files
  present in `vendor/acme/private-lib`. Cleanup: app deleted 204, Zot
  `php-private` manifests/dir removed (catalog `[siren, stratus/php,
  stratus/rust]`), node `php-private`/`buildkit` images removed, stub/git
  daemon stopped, temp dirs removed; 6 pods, 0 Jobs, apps `[siren]`,
  staging HTTP/HTTPS 200, disk **~4.9 GiB free** on `/`. Tests control plane
  **358** (+5), php-image 1 extended; fmt/clippy clean; release rebuilt via
  watchdog (73s) and restarted detached. Next candidate: Laravel PHP private
  npm authentication live proof (BuildKit `npm_token` secret via `NPM_TOKEN`,
  token absent from image/layers/logs).
- **Loop 797 shipped:** Laravel PHP negative/doctor fixtures. Added committed
  `deploy/images/php/fixtures/negative/unsupported-app` (`php ^8.2`,
  `ext-imagick`, no `composer.lock`) and `incomplete-app` (`php ^8.5`, no
  `composer.lock`, `package.json` without a lockfile) manifests; Rust doctor
  tests load the fixtures from disk and assert check IDs, severities, and fix
  wording; `scripts/test-php-image.py` snapshot-checks both manifests. Doctor
  messages now include concrete fixes (`Set APP_DEBUG=false`,
  `php artisan key:generate --show`, `composer update --lock`, commit a
  package lockfile). Verified live on kind with throwaway `doctor-negative`
  app/env (`replicas: 2`, production SQLite/local disk/file cache+session,
  `PHP_VERSION=8.2`, `PHP_RUNTIME=swoole`, `OCTANE_WORKERS=0`, no APP_KEY):
  API/CLI/MCP returned status blockers with 6 blockers / 5 warnings and the
  fix text, CLI exited 1; repository facts verified live through a local
  GitHub stub with `acme/unsupported` (blockers unsupported_php_requirement +
  missing_php_extension, warning missing_composer_lock) and
  `acme/incomplete` (warnings missing_composer_lock, missing_package_lock,
  octane_package_missing). Cleanup: apps 204, GitHub disconnected, stub
  stopped, control plane restarted on the normal launcher; 6 pods, 0 Jobs,
  staging `/up` + `/api/version` 200, API health 200, disk **~4.3 GiB free**
  on `/`. Tests control plane **353** (+2), php-image 1 extended; fmt clean;
  release rebuilt via watchdog and restarted detached. Next candidate:
  Laravel PHP private Composer authentication live proof (BuildKit
  `composer_auth` secret; token absent from image, layers, and logs —
  docs/37 §7 item 7).
- **Loop 796 shipped:** Laravel PHP monorepo root-directory fixture.
  `crates/domain/src/build.rs` adds `BuildSpec.root_directory` and
  `normalize_root_directory` (relative path components only; `..`, absolute,
  backslash, and shell characters rejected), renders the generated PHP/Rust
  Dockerfile `COPY` from the subdirectory (`COPY --chown=1000:1000 apps/shop
  /workspace`) while build commands still run in `/workspace`;
  `services/build.rs::plan_for_runtime_with_root` normalizes the app's
  `root_directory`, exposes it on `BuildPlan` (OpenAPI + Rust client), and both
  build-plan and deploy pass it; `GithubClient::detect` and
  `POST /organizations/{org}/github/detection?root_directory=` detect
  `composer.json` inside the configured subdirectory (set-repository-web uses
  the app's root). Added committed monorepo fixture
  `deploy/images/php/fixtures/monorepo/apps/shop` (snapshot checked by
  `scripts/test-php-image.py`). Verified live on kind with git-served fixture
  (`git://host.docker.internal:9418/monorepo.git`, commit `b9e0190`), app
  `php-monorepo` + env `php-monorepo-env`: build-plan returned `root_directory:
  apps/shop` and `COPY --chown=1000:1000 apps/shop /workspace`; invalid
  `root_directory: ../escape` returned 422 on build-plan and deploy; deploy response `deployment_id` 264
  cloned and built in-cluster using `moby/buildkit:rootless`
  loaded into the kind node, build log showed the `apps/shop` COPY and
  `composer install`, image `host.docker.internal:5050/php-monorepo:manual-264`
  deployed, default `php artisan migrate --force` wrote row
  `1|monorepo-e2e` in `monorepo_php`, `/up` 200, `/env` showed
  `release=monorepo-e2e`, `db_ok=true`, `db_rows=1`, `app_env=production`,
  `/` returned `{"service":"php-fixture","release":"monorepo-e2e"}`, pod logs
  showed entrypoint render/optimize/php-fpm ready. Cleanup: apps deleted 204
  (env/pods gone), database dropped, Zot `php-monorepo` manifest deleted
  (catalog `[siren, stratus/php, stratus/rust]`), node `php-monorepo` and
  `moby/buildkit:rootless` images removed, git daemon stopped, temp dirs
  removed; 6 pods, 0 Jobs, gateway/staging HTTP+HTTPS 200, API health 200, disk
  **~4.4 GiB free** on `/`. Tests domain **64** (+2), control plane **351**
  (+2), client 5, php-image 1 extended; fmt/clippy clean; control plane release
  rebuilt via watchdog (76s) and restarted detached. Next candidate: Laravel PHP
  negative/doctor fixtures (docs/37 §7 item 8).
- **Loop 795 shipped:** Laravel PHP fixture Reverb publish and gateway
  fan-out. `deploy/images/php/fixtures/laravel-app/artisan`'s `reverb:start`
  server is now a non-blocking `stream_select` event loop that handles
  WebSocket clients and HTTP requests concurrently: Pusher `pusher:subscribe`/
  `pusher:unsubscribe` track channels and answer
  `pusher_internal:subscription_succeeded`, `pusher:ping` answers
  `pusher:pong`, and `POST /apps/<id>/events` (single/channels/batch_events)
  broadcasts `{event, channel, data}` frames to subscribed sockets and returns
  JSON `{published, recipients}` (plus `/health`, `/up`, `/`). Logs report
  `fixture reverb:start subscribed channel=...` and `published event=...
  channel=... recipients=...`. `scripts/test-php-image.py` snapshots the new
  subscribe/publish/ping markers. Verified live on kind with throwaway
  `php-reverb-fanout` (`php-laravel`) + `php-reverb-fanout-env` (prebuilt
  fixture image from Zot PHP base): deploy 262 succeeded; `POST .../reverb`
  replicas 2 returned host `ws.php-reverb-fanout-env.siren.local` and two Reverb
  pods Ready; a raw WS probe through gateway `18084` subscribed to `orders`,
  got pong, published `POST /apps/10001/events` `order.created` through the
  gateway (`200 {"published":1,"recipients":1}`), received the event frame on
  the subscribed socket, gateway logged `fanned out reverb event
  host=ws.php-reverb-fanout-env.siren.local endpoints=2`, subscriber pod logged
  `subscribed channel=orders`/`published ... recipients=1` and the other pod
  `published ... recipients=0`. Cleanup: detach 200, app delete 204 (Reverb/
  env Deployments + pods gone), Zot `stratus/php-fixture:fanout` manifest
  deleted (catalog `[siren, stratus/php, stratus/rust]`), node/Docker fixture
  images and temp probe/build dirs removed; 6 pods, 0 Jobs, gateway/staging
  HTTP+HTTPS 200, API 200, disk **~4.4 GiB free** on `/`. Tests unchanged
  (fixture snapshot script extended; control plane 349); no Rust rebuild
  needed. Next candidate: Laravel PHP monorepo root-directory fixture
  (`composer.json` in a subdirectory, docs/37 §7 item 6).
- **Loop 794 shipped:** Laravel PHP fixture Reverb injection and gateway
  WebSocket routing. `services/reverb.rs::reverb_command` runs
  `["php","artisan","reverb:start"]` for `php-laravel` and keeps
  `<binary> reverb:start` for Laravel Rust; `attach` takes the application
  runtime (`attach_for` loads the owning application, import passes the new
  app runtime). The fixture `artisan` gained a Pusher WebSocket handshake
  server for `reverb:start` and `/env` now reports `reverb_aliases`,
  `reverb_configured`, `reverb_host`, `reverb_scheme`, and `pusher_host`;
  `php-laravel.yaml` documents the Reverb command/env list; `test-php-image.py`
  checks them. Verified live on kind with throwaway `php-reverb-probe` app +
  `php-reverb-env` env (prebuilt fixture image from Zot PHP base): deploy 261
  succeeded, `/env` before attach had all aliases false, attach returned
  `ws.php-reverb-env.siren.local`, the Reverb CR/Deployment command was
  `["php","artisan","reverb:start"]` with pod logs
  `fixture reverb:start listening host=0.0.0.0 port=8080`, app pod `.env`
  had all 17 Reverb/Pusher keys, gateway `/env` reported
  `reverb_configured: true` and all aliases true, and a raw WebSocket probe
  through gateway `18084` got `101 Switching Protocols` + `pusher:
  connection_established` (`socket_id: fixture.NgiU`); detach 200 removed the
  CR/Deployment and env keys; cleanup app 204, 6 pods, 0 Jobs, Zot catalog
  `[siren, stratus/php, stratus/rust]`, fixture images/temp removed. Tests
  control plane **349** (+1), php-image 1 extended; fmt clean; control plane
  release rebuilt via watchdog (77s) and restarted detached. Next candidate:
  Laravel PHP Reverb fixture publish/fan-out (Pusher HTTP publish through the
  gateway with WebSocket client receive) — extends this loop's fixture and
  docs/37 §7 item 4.
- **Loop 793 shipped:** Next scheduled wake timestamp. `crates/domain/src/schedule.rs`
  adds `next_cron_occurrence` (strictly next UTC minute across the cron, with
  an eight-year horizon for Feb 29) and `format_utc` (RFC 3339 `Z`);
  `services/environments.rs::schedule_next_wake_at_from_spec` picks the
  earliest next occurrence across captured `scheduleWakeTimes`.
  `GET /environments/{environment}/status` now returns `schedule_next_wake_at`
  (nullable), documented in OpenAPI and the generated Rust client; the
  dashboard Scaling and scheduler section shows `Next scheduled wake (UTC)`,
  and CLI `env-status` appends `— next <timestamp>` to the captured wakes line.
  Verified live on kind with throwaway `wake-next-probe` app +
  `wake-next-observe` env patched to `replicas: 0`, `scaleToZero: true`,
  `scheduleWakeTimes: ["15 1 * * *","*/15 * * * *"]`: status API returned
  `schedule_next_wake_at` at the next `*/15` boundary (`01:45:00Z`, then
  `02:00:00Z`), CLI printed `scheduled wakes: 2 (...) — next ...`, MCP
  `get_environment_status` returned the field, dashboard
  `/environments/wake-next-observe` props contained the timestamp; staging
  status returned `null` and CLI `scheduled wakes: none`; cleanup app 204 (CR
  gone), 6 pods, 0 Jobs, health/staging HTTP+HTTPS 200, API auth 200, Zot
  catalog unchanged, disk ~4.4 GiB free at handoff (4.6 at cleanup). Tests
  domain **62** (+1), control
  plane **348** (+1), CLI **6** (updated), client 5 (updated); fmt/clippy
  clean; control plane/CLI release rebuilt via watchdog (84s/25s) and restarted
  detached; frontend types/build clean. Next candidate: Laravel PHP fixture
  Reverb env injection (`REVERB_*`/`PUSHER_*`) and gateway WebSocket routing
  (docs/37 §7 item 4).
- **Loop 792 shipped:** PHP wake-time observability.
  `services/environments.rs::schedule_wake_times_from_spec` reads captured
  `scheduleWakeTimes` from the CR spec; `GET /environments/{environment}/status`
  now returns `schedule_wake_times` and `schedule_wake_count` alongside
  readiness/replicas, documented in OpenAPI and the generated Rust client.
  Dashboard environment page passes `schedule_wake_times` and shows
  "Captured scheduled wakes (N)" in Scaling and scheduler; CLI `env-status`
  prints `scheduled wakes: N (cron, ...)` (or `none`); MCP
  `get_environment_status` returns the new fields through the API. Verified
  live on kind with throwaway `wake-probe` app + `wake-observe` env patched to
  `replicas: 0`, `scaleToZero: true`, `scheduleWakeTimes:
  ["15 1 * * *","*/15 * * * *"]`: status API returned both expressions and
  count 2, CLI printed `scheduled wakes: 2 (15 1 * * *, */15 * * * *)`, MCP
  `tools/call get_environment_status` returned the same, dashboard
  `/environments/wake-observe` props contained the list; cleanup app 204 (CR
  gone), 6 pods, 0 Jobs, health/staging HTTP+HTTPS 200, API auth 200, Zot
  catalog unchanged, disk ~4.5 GiB. Tests control plane **347** (+1), CLI
  **6** (+1), client 5; fmt/clippy clean; control plane/CLI/MCP release
  rebuilt via watchdog and restarted detached; frontend types/build clean.
  Next (shipped in loop 793): compute the next UTC wake timestamp from captured
  cron expressions and show it alongside `schedule_wake_times` in environment
  status/dashboard/CLI.
- **Loop 791 shipped:** Laravel PHP deploy-time `schedule:list` wake capture.
  `crates/domain/src/schedule.rs` adds dependency-free 5-field UTC cron
  validation/matching and `parse_schedule_list` (Laravel table/plain rows);
  PHP deploys run `php artisan schedule:list` as a one-shot Job after rollout
  (image + env/secrets/resources), parse its log, and patch
  `spec.scheduleWakeTimes` on the `Environment` CR (best-effort; failure only
  logs a warning). `EnvironmentSpec`/CRD add `scheduleWakeTimes`; operator
  wakes sleeping `scaleToZero` envs (`replicas: 0`, `scheduler: true`, not
  paused, outside asleep awake window) when a captured UTC cron is due by
  patching `replicas: 1`, requeueing <=15 s while times are stored. Existing
  scheduler APIs/dashboard/CLI/MCP stay unchanged; PHP doctor schedule guidance
  now notes capture + `onOneServer()` caveat; fixture artisan supports
  `FIXTURE_SCHEDULE_CRON`/`FIXTURE_SCHEDULE_TASK`. Verified live on kind with
  throwaway `php-wake-probe`/`php-wake-probe-env` (prebuilt fixture image from
  Zot PHP base): deploy 259 stored `["* * * * *"]`, deploy 260 with
  `FIXTURE_SCHEDULE_CRON=15 1 * * *` replaced it with `["15 1 * * *"]`,
  CronJob kept `php artisan schedule:run`; CR `replicas: 0` at 01:13:54 UTC
  stayed asleep through 01:15:02 and operator logged wake + patched
  `replicas: 1` at 01:15:09, Deployment `1/1` Ready; cleanup app 204 (CR/
  CronJob/jobs/pods gone), Zot fixture manifest deleted (catalog
  `[siren, stratus/php, stratus/rust]`), host/node fixture images/temp files
  removed; 6 pods, 0 Jobs, health/API/staging HTTP+HTTPS 200, disk ~4.7 GiB.
  Tests domain **61** (+3), control plane **346** (+1), operator **33** (+1);
  fmt/clippy `-D warnings` clean. Next: PHP runtime follow-up — expose captured
  wake times in environment status/dashboard (observability), or pick from
  docs/10.
- **Loop 790 shipped:** Laravel PHP runtime Phase 9 (fixture E2E + previews +
  scale-to-zero). Fixed preview database branching for resource-backed
  environments: `services/preview_branches.rs::resolve_database_url` /
  `base_database_url` resolve the base `DATABASE_URL` from explicit sealed
  `spec.env` first, then `envFrom` secrets (org, `<resource>-env`, env secret)
  in operator priority order; `create_preview` and `refresh_database` use it
  (refresh also reads sealed env via `variables_from_spec`). Previously
  resource-backed bases returned `base environment ... has no DATABASE_URL`
  because managed/external URLs live in `<resource>-env` Secrets. Unit test
  covers explicit/envFrom precedence/blanks. Verified live on kind with the
  committed fixture served over a local git daemon (`main` `6691061`,
  `preview-branch` `3c0808c`), external Postgres + Valkey, and env
  `phpe2e-main`: deploy 257 built `manual-257` via in-cluster Job, `/up` 200,
  `/env` release e2e-main/db_ok/db_rows=1/redis_ok/all DB_*/REDIS_* aliases,
  0600 env, config cached, logs; scheduler `schedule:run` + `schedule:list`;
  queue `phpe2eq` worker `queue:work --queue=notifications` grace 90/sizing
  and one-off `--once` inserted a row; preview PR 9 (`database_branch=true`)
  copied `phpe2e` -> `phpe2e_pr_9`, spec got branch DATABASE_URL + DB_* aliases,
  deploy 258 built branch commit `3c0808c` -> `manual-258`, `/up` 200 and
  `/env` release e2e-pr9 with branch DB; refresh created
  `phpe2e_pr_9_1797469000489` and dropped the old branch; delete 204 dropped
  the branch DB, removed CRs/env, host 404, previews []; scale-to-zero idle
  replicas 0 then wake `/up` 200 in 12.11s. Cleanup: app 204 cascade, DB
  dropped, branch jobs/Zot phpe2e manifests/node phpe2e+buildkit+stale fixture
  images/git daemon/temp dirs removed; 6 pods, 0 Jobs, staging HTTP/HTTPS 200,
  API auth 200, disk ~4.3 GiB. Tests control plane **345** (+1), client 5; fmt
  and clippy `-D warnings` clean. Next: deploy-time `schedule:list` wake
  capture (docs/37 §5.4/§9).
- **Loop 789 shipped:** Laravel PHP runtime Phase 8 (doctor rules + effective
  runtime summary surfaces). `services/doctor.rs` adds PHP checks for
  unsupported `PHP_RUNTIME`, invalid `OCTANE_WORKERS`/Laravel Cloud override,
  prebuilt images without `deployCommand`, and (using best-effort, 4s-timeout
  GitHub root/`composer.json` facts when the org has a token and repo is
  `owner/name`) missing `composer.lock`, package lockfiles, unsupported/legacy
  `require.php`/`config.platform.php`, `ext-*` requirements missing from the
  base image, and `PHP_RUNTIME=octane`/managed Reverb package requirements;
  adds queue-worker sizing/grace and scheduler guidance plus an Octane runtime
  note. Existing Rust rules unchanged. `services/runtime_commands.rs` resolves
  a `RuntimeSummary` (`runtime`, `php_version`, `server`, `octane_workers` +
  source, schedule/queue/deploy commands, health path/delay/period, worker
  sizing) exposed as `doctor.runtime` in `GET /environments/{env}/doctor` and
  the dashboard environment page (new Runtime section), printed by CLI
  `stratus doctor`, and returned by MCP `environment_doctor`; OpenAPI,
  generated Rust client (243 models / 362 methods), and tracked frontend build
  refreshed. Verified live on kind with a throwaway `php-doctor-probe` app +
  `doctor-probe` env (`PHP_RUNTIME=octane`, 512Mi memory, `PHP_VERSION=8.4`,
  `APP_DEBUG=true`, SQLite, file/local settings): doctor returned 3 blockers
  (`app_debug`, `missing_app_key`, `sqlite_production`), 2 warnings
  (`legacy_php_version`, `local_filesystem`), 4 infos (Octane + queue/schedule/
  proxy guidance), and runtime summary `php-laravel server=octane
  octane_workers=5 (memory-derived)`, schedule `php artisan schedule:run`,
  queue `php artisan queue:work --queue=<name>`, deploy
  `php artisan migrate --force`; CLI doctor printed the runtime line and
  checks, MCP `environment_doctor` returned status `blockers`, server `octane`,
  workers `5`; staging doctor (Laravel Rust) showed runtime `laravel-rust`,
  schedule `./app schedule:run`, queue `./siren queue:work --queue=<name>`,
  deploy `/usr/local/bin/siren migrate --force` and unchanged warnings/info.
  Control plane + CLI + MCP rebuilt via watchdog (74s/24s/33s) and restarted
  detached; frontend types/build clean. Cleanup: probe env/app deleted
  (cascade CR/deployments), 6 pods, 0 Jobs, staging HTTP/HTTPS 200, Zot catalog
  `siren, stratus/php, stratus/rust`, disk ~4.7 GB. Tests control plane
  **344** (+4), client 5; fmt clean. Next: Phase 9 E2E fixtures + previews/
  scale-to-zero live verification (deploy-time `schedule:list` wake capture
  remains a follow-up).
- **Loop 788 shipped:** Laravel PHP runtime Phase 7 (Octane/FrankenPHP mode +
  worker sizing/override). Added `PHP_RUNTIME=fpm|octane` validation on
  build-plan/deploy (unsupported -> 422), `stratus_domain::PhpServer`
  (`-octane-bookworm` base variant, `ENV PHP_RUNTIME=octane`), domain
  `php_octane_workers` (one third of FPM pool, min 1) with an Octane
  Dockerfile snapshot; `deploy/images/php/Dockerfile.octane` (FrankenPHP/Caddy
  variant), `--server octane` in `scripts/build-php-image.sh`, workflow matrix
  entries for 8.5/8.6 octane, runtime-spec server block, fixture snapshot
  checks; `php-entrypoint` starts/supervises
  `php artisan octane:start --server=frankenphp --host=0.0.0.0 --port=8080
  --workers=<n>` when `PHP_RUNTIME=octane`, derives workers from cgroup memory
  or honors `OCTANE_WORKERS` / `LARAVEL_CLOUD_OCTANE_WORKERS` (wins 1..512),
  shares `.env` render/optimize/log forwarding/graceful drain, filters Octane
  knobs from `.env`, and `--check` validates frankenphp. Fixture artisan adds
  `octane:start` (execs PHP built-in server) and `/env` reports
  `php_runtime`/`octane_workers`. Verified live on kind with a throwaway
  fixture image and updated Zot PHP base: invalid `PHP_RUNTIME=swoole`
  build-plan/deploy **422**; octane build-plan showed `ENV PHP_RUNTIME=octane`;
  deployment 255 succeeded with 512Mi -> `octane workers=5 (memory 512MB)`,
  fixture command `server=frankenphp host=0.0.0.0 port=8080 workers=5`, `/up`
  200, `/env` `php_runtime=octane`, `.env` 0600/1000 with only
  `FIXTURE_RELEASE` (PHP knobs filtered); staged
  `LARAVEL_CLOUD_OCTANE_WORKERS=7` -> deployment 256 succeeded with
  `octane workers=7 (override)`, `/env octane_workers=7`, `/up` 200;
  scale-to-zero idle -> replicas 0/0 pods, wake `/up` 200 in 12.16s. Cleanup:
  app/envs/CR/deployments deleted (204), Zot `stratus/php-fixture` manifest
  deleted (catalog siren, stratus/php, stratus/rust), local Docker fixture/base
  images and temp dirs removed, node fixture image removed; 6 pods, 0 Jobs,
  health/staging HTTP+HTTPS 200, disk ~4.7 GB. Tests domain **58** (+2),
  control plane **340** (+1), php-image 1 extended; fmt clean. Caveat:
  `-octane-bookworm` FrankenPHP Dockerfile validated by offline matrix/snapshot
  and workflow wiring, not built locally (Docker Hub pull skipped under tight
  disk). Next: Phase 8 doctor rules + surfaces (`schedule:list` wake capture
  follow-up).
- **Loop 787 shipped:** Laravel PHP runtime Phase 6. Added control-plane
  `services/runtime_commands.rs` (PHP `schedulerCommand` default
  `php artisan schedule:run`, runtime-aware scheduler run/list commands, PHP
  queue default `php artisan queue:work --queue=<name>` with explicit
  overrides preserved), queue worker pod env sizing/security/90 s grace in the
  operator, and fixture `schedule:run`/`queue:work` support. Verified live on
  kind with a throwaway fixture image: CR/CronJob `php artisan schedule:run`,
  scheduler API/log `fixture schedule:run ok`, `schedule` API
  `php artisan schedule:list`, queue CR/Deployment
  `php artisan queue:work --queue=notifications` with limits `memory=256Mi`
  requests `cpu=100m` grace 90, worker pod Running + started log, command
  `php artisan queue:work --queue=notifications --once` -> `fixture
  queue:work ok queue=notifications` and DB row; cleanup cascade + Zot/node/
  docker images/table removed; 6 pods, 0 Jobs, health/staging HTTP/HTTPS 200,
  disk ~4.7 GB. Tests: control plane **339**, operator **32**, php-image 1
  extended. Next: Phase 7 Octane/FrankenPHP + worker sizing/override
  (deploy-time `schedule:list` wake capture is a follow-up).
- **Loop 786 shipped:** Laravel PHP runtime Phase 5. Added
  `deploy/images/php/fixtures/laravel-app/` (composer.json, executable
  `artisan` with migrate/optimize/schedule:list, `public/index.php` with
  `/up`/`/env`/`/log`) and extended `scripts/test-php-image.py` snapshot
  checks. Live on kind: git-built fixture app (`phpfx` `git://...:9418`,
  in-cluster build Job from Zot PHP 8.5 base), default `php artisan migrate
  --force` deploy command (audit output `fixture migrate ok ... rows=1`,
  Postgres row v1), `/up` 200, `/env` showing `db_ok`/`redis_ok`, all
  `DB_*`/`REDIS_*` aliases, `config_cached` after `.env`, `.env` mode 0600
  owner 1000, log forwarding, zero-downtime v1->v2 redeploy (1392/1392 200)
  and rollback to release 252 (648/648 200, config restored), scale-to-zero
  idle then wake **200 in 12.06s**. Found and fixed a gateway race:
  `idle_watcher` could scale a host back to zero mid-wake when
  `sleepTimeoutSeconds` was shorter than PHP warm-up; added `waking` set +
  idle-clock reset on wake and `should_scale_down` unit test (gateway source
  only; running dev gateway image is the old binary, rebuild before relying
  on short sleep timeouts). Cleanup: app/env/resources/secrets/DB/Zot/node
  images/git daemon gone; catalog back to `siren`, `stratus/php`,
  `stratus/rust`; 6 pods, 0 Jobs, health/staging HTTP+HTTPS 200, disk ~1.8 GB
  free. Tests: php-image 1 extended; gateway 48 (33 lib + 15 bin). Next:
  Phase 6 queues/Horizon, scheduler, worker sizing.
- **Loop 785 shipped:** Laravel PHP runtime Phase 4. Added
  `crates/domain/src/resources.rs` URL parsers/aliases (`DB_CONNECTION` pgsql/
  mysql, `DB_HOST`, `DB_PORT`, `DB_DATABASE`, `DB_USERNAME`, `DB_PASSWORD`;
  `REDIS_HOST`, `REDIS_PORT`, `REDIS_PASSWORD`, `REDIS_DB`,
  `REDIS_CACHE_DB`) with sync helpers that preserve explicit overrides.
  Operator managed Database/Cache env secrets, control-plane external
  attachments, and preview database branch create/refresh now emit/update the
  Laravel aliases alongside `DATABASE_URL`/`REDIS_URL`. `PHP_VERSION` from
  environment variables selects the PHP base image (`8.5` default, `8.6`,
  patch forms normalize; unsupported -> 422 on build-plan and deploy);
  `STRATUS_BUILD_BASE_IMAGE_PHP` still wins locally. PHP environments default
  to `healthInitialDelaySeconds=10`/`healthPeriodSeconds=5` (`/up`), migrate
  default stays `php artisan migrate --force`. Docs 07/17/19/30/31/37 updated.
  Verified live: throwaway PHP app/env build-plan (`deploy_command`,
  PHP_VERSION 8.6 hydrated in build_env), env CR probe defaults, 8.2 build-plan
  422 (dev base-image override masks the 8.6 tag locally), external DB/cache
  secrets with all aliases; probe app/env/db/cache deleted, 6 pods, 0 Jobs,
  health/staging HTTP+HTTPS 200, disk ~2.3 GB free. Tests domain **56** (+6),
  control-plane **337** (+2), operator 31; clippy/fmt clean.
- **Loop 784 shipped:** Laravel PHP runtime Phase 3 (`docs/37` §5.1).
  Replaced the `php-entrypoint` stub with the runtime supervisor: renders
  `/workspace/.env` atomically from container runtime env (0600, uid 1000,
  escaped values, base-image/Kubernetes service-link/internal vars filtered),
  creates `storage/` + `bootstrap/cache/` dirs, runs `php artisan optimize`
  after the render only for `STRATUS_CONFIG_CACHE=runtime`, computes PHP-FPM
  `pm.max_children` from cgroup v2/v1 memory (`floor(mb/30)`, clamp 2-512,
  default 4, `PHP_FPM_MAX_CHILDREN` override), starts Nginx 8080 + PHP-FPM
  with runtime `/tmp/stratus/php-fpm.conf`, tails
  `storage/logs/laravel.log` to stdout, and drains gracefully on
  SIGTERM/INT/QUIT (SIGQUIT to children, timeout, escalation). Dockerfile adds
  `STOPSIGNAL SIGTERM` (upstream php-fpm inherits SIGQUIT). Updated README,
  test-php-image Phase 3 assertions, docs 07/08/16/17/19/30/31/37. Verified
  locally and live in kind from the Zot PHP base with a throwaway fixture:
  `.env` 0600/1000 with only 5 injected keys, `/up` 200, optimize marker
  after `.env`, pm.max_children=17 on 512Mi, log tail forwarded, TERM ->
  pod Succeeded exit 0; fixture/repo/tags/images cleaned. Tests unchanged
  (php-image 1 extended; domain 50, control-plane 335, operator 31); 6 pods,
  0 Jobs, health/staging HTTP+HTTPS 200, disk ~3.2 GB free. Next: Phase 4
  deploy lifecycle wiring, PHP version setting, resource aliases.
- **Loop 783 shipped:** Laravel PHP runtime Phase 2 (PHP build plan/Dockerfile).
  `BuildSpec` carries `build_env`, `build_secrets` (`composer_auth`,
  `npm_token`), and `config_cache`; PHP Dockerfile has optional BuildKit secret
  mounts (`mode=0444`), exports `COMPOSER_AUTH`/temporary `npmrc`, renders
  non-secret `.env` (filters keys/tokens/credentials/invalid entries) and
  removes it before layer commit, and skips config cache by default
  (`ENV STRATUS_CONFIG_CACHE=runtime`; `STRATUS_PHP_CONFIG_CACHE=build` opt-in).
  Fixed non-root `COPY --chown=1000:1000 . /workspace` (removed failing
  `chown -R`, caught live). `BuildPlan` exposes the new fields;
  `build-plan?environment=<slug>` and deploy-time PHP plans hydrate only
  non-secret environment variables; OpenAPI/Rust client/TS schema, fixture
  snapshots, runtime spec, docs 07/08/17/19/30/31/37 updated. Verified live:
  probe app/env plan filtered APP_KEY/DATABASE_URL/STRIPE_SECRET/NPM_TOKEN and
  showed only APP_NAME/ASSET_URL; unknown env 404; Rust plan unchanged;
  BuildKit 0.35.1 built the generated Dockerfile against Zot PHP 8.5 with both
  secrets and verified `.env` contents/hashes, final tar/log free of `.env`,
  npmrc, and secrets; second build without secrets succeeded; probe app/CR/
  secrets and BuildKit container cleaned. Tests domain **50** (+7),
  control-plane **335** (+4), operator 31, php-image 1; fmt/clippy/tests clean.
  6 pods, 0 Jobs, health/staging HTTP+HTTPS 200, disk ~4.0 GB free on `/`
  (~2.7 GB Docker VM). Next: Phase 3 runtime entrypoint/container.
- **Loop 782 shipped:** Laravel PHP runtime Phase 1 (`docs/37` §4.1/§8).
  Added `deploy/images/php/` (Debian bookworm PHP-FPM 8.5/8.6 matrix with
  `NODE_VERSION` 22/24 build arg, Nginx, Composer 2, MySQL/Postgres clients,
  Laravel extensions `bcmath ctype curl dom exif fileinfo gd intl mbstring
  openssl pcntl pdo_mysql pdo_pgsql pgsql redis sodium xml zip opcache` checked
  at build time, user `1000:1000`, `/workspace` writable `storage`/
  `bootstrap/cache`, OCI + `dev.stratus.*` labels, Nginx/PHP-FPM/php.ini
  configs and a `php-entrypoint --check` stub). Added
  `scripts/build-php-image.sh` (build 8.5/8.6, `--push` to local Zot,
  `--load-kind`, `--node 24`), `scripts/test-php-image.py` fixture snapshot
  (`deploy/images/php/fixtures/expected-images.json`), `php-base` multi-arch
  workflow job with SBOM/secret-scan uploads, `make ci`/CI checks, and
  `STRATUS_BUILD_BASE_IMAGE_PHP` runtime-specific override in deploy +
  build-plan (Rust still uses `STRATUS_BUILD_BASE_IMAGE`). Docs
  07/17/19/30/31/33/37 and image READMEs updated. Verified live on kind: built
  PHP 8.5 image (1m24s), `php-entrypoint --check` → PHP 8.5.13 / Node v22.24.0
  / Composer 2.11.4, uid 1000, Nginx+PHP-FPM served a mounted `index.php`
  (`200 php-ok 8.5.13`), pushed to Zot (`sha256:3ba405e6…`), kind Pod
  `php-base-probe` pulled and succeeded with the same check output, then pod,
  node image, and local Docker tag removed (Zot tag kept for Phase 2).
  Control plane rebuilt via watchdog (1m22s) and restarted detached with
  `STRATUS_BUILD_BASE_IMAGE_PHP=host.docker.internal:5050/stratus/php:8.5-fpm-bookworm`;
  siren build-plan stayed on `stratus/rust:1.100-bookworm`, throwaway
  `php-phase1-probe` build-plan showed `FROM host.docker.internal:5050/stratus/php:8.5-fpm-bookworm`
  (composer cache true/cargo false) and was deleted; staging HTTP/HTTPS 200,
  6 pods, 0 Jobs. PHP 8.6 statically validated (manifest inspect + fixture/
  workflow snapshot), not built due to ~2.5 GB Docker VM headroom. Tests:
  domain **43** (+1), control-plane **331** (+2), php-image 1; 490 total. Disk
  ~4.1 GB free on `/` (~3.6 GB VM). Next: Phase 2 PHP Dockerfile/build plan.
- **Loop 781 shipped:** ralph sentinel false-positive fix + disk cleanup.
  The loop-780 `--for 1h` run stopped after one clean iteration because the
  sentinel check grepped the whole log for `NO_UNBLOCKED_CANDIDATES`, which
  the agent's docs/08 read output contained; `scripts/ralph.sh` now checks
  only a standalone sentinel in the last five non-empty lines after stripping
  ANSI (`has_no_unblocked_sentinel`). Verified with fake binaries: work run
  quoting docs text completes 2/2 iterations, true sentinel exits 0 cleanly,
  sentinel+commit and silent no-commit exit 1. Cleaned go-build/pnpm/Homebrew/
  python caches and `/private/tmp/lr-check` + `.nx`; ran Docker builder/image
  prune: disk 2.3 -> 3.9 GB free host (1.51 GiB freed). No product code/tests
  changed (474 total).
- **Loop 780 shipped:** Laravel PHP runtime Phase 0 (`docs/37`). Added
  `packages/runtime-specs/php-laravel.yaml`, `stratus_domain::RuntimeKind`
  (`laravel-rust`, `php-laravel`), `BuildRuntime::LaravelPhp` /
  `BuildSpec::laravel_php("8.5")` with a PHP Dockerfile renderer (composer/npm
  caches, `/usr/local/bin/php-entrypoint`, `php artisan migrate --force`), and
  `plan_for_runtime` used by build-plan/deploy. Applications accept `runtime`
  on create/update/import (unknown -> 422; blank create defaults to
  laravel-rust), export/duplicate preserve it, GitHub detection returns
  `php-laravel` (supported) only when `composer.json` requires
  `laravel/framework` (plain PHP stays unsupported with a reason), and doctor
  dispatches per runtime (Rust rules untouched; PHP initial rules for
  APP_DEBUG/APP_KEY/PHP version/SQLite production/file cache+session with
  replicas/database queue replicas/local disk/Reverb/trusted proxies). CLI
  `ship --runtime` + `app-update --runtime`, MCP `update_application`, dashboard
  runtime selector, OpenAPI schemas, and generated client refreshed. Verified
  live on kind: created `php-phase0-probe` runtime `php-laravel` (200), build
  plan showed `FROM ghcr.io/stratus/php:8.5-fpm-bookworm`, `php-entrypoint`,
  composer cache mount true / cargo false; unknown `node`/`python`/`ruby`
  runtime on create/patch/import-preview -> **422**; PATCH round-trip
  laravel-rust -> php-laravel; staging doctor unchanged (warnings 1/info 2);
  probe deleted (204); 6 pods, 0 Jobs, `/up` 200, staging 200. Control
  plane/CLI/MCP rebuilt and restarted detached; frontend types/build clean.
  Tests: domain **42** (+5), control-plane **329** (+8), operator 31,
  api-client 5; disk ~2.4 GB free. Next: Phase 1 PHP base image.
- **Loop 779 shipped:** Siren Laravel Rust 0.4 live rollout. Fixed the Zot
  registry by copying the `siren`/`stratus` trees into a fresh
  `/Volumes/PortableSSD/stratus-zot/registry` (the old exFAT/fskit bind mount
  listed top-level dirs but failed every subdirectory read; dropped the 3.4 GB
  `_trivy` cache), restarted `stratus-zot` (`/v2/_catalog` **200**), loaded the
  cached `moby/buildkit:rootless` image from the kind node into Docker, and
  started BuildKit on `127.0.0.1:1234`. Synced `../laravel-rust` (`fd8ff84`) to
  `/tmp/siren-build-src`, built through the control plane
  (`POST /api/environments/staging/deploy {}`), and pushed
  `host.docker.internal:5050/siren:manual-250`
  (`sha256:ae1055d3ce7b2d03f279813a6ae3b15c4f6b04d56f3145db230515bafebb29af`).
  Deployment **250** succeeded with staging pod `staging-fb4cb8cc6-dw78m` 1/1
  Running and `staging-reverb` on `manual-180`. Verified live: `/up` 200,
  `/siren` HTTP 200 (4579 bytes, `Siren Demo status`), HTTPS 200, `/api/version`
  `{"laravel":"0.4.0"}`, 6 pods, 0 Jobs. Cleaned up BuildKit container,
  `registry.old`, and probe temp files; pruned old kind-node probe images and
  kept `siren:linux` for production wake. Disk ~4.0 GB free host / ~3.5 GB
  Docker VM. No Stratus code/tests changed (321 control-plane / 474 total);
  docs/07/08/19 updated. Recreated `/tmp/stratus-token` as token `resume779`.
- **Loop 778 shipped:** Siren Laravel Rust 0.4 upgrade (compiling/tested
  stage). In `../laravel-rust`, bumped `laravel-rust` from 0.2 to 0.4 (lockfile
  refreshed offline), renamed `AnyTransaction` to `Transaction` in all 14
  migrations, updated `RequestGuard::user` to `&mut Request`, and refreshed
  Siren docs to 0.4.0. Verified with `cargo fmt --check`, `cargo clippy
  --all-targets -- -D warnings`, `cargo test` (93 passed, 0 failed against an
  isolated `siren_test` database, dropped afterwards), and `cargo run --
  route:list` (includes `/api/{fallback}`). Siren commit `fd8ff84`. Live
  staging rollout is pending because Docker Hub pulls are blocked and Zot
  returns 503 (missing `/Volumes/PortableSSD/stratus-zot/registry`); staging
  still serves deployment 249 HTTP/HTTPS 200, 6 pods, 0 Jobs. No stratus
  code/tests changed (474 total); docs/07/19 updated. Disk ~1.4 GiB.
- **Loop 777 shipped:** Laravel Rust 0.4 control-plane upgrade. Bumped
  `apps/control-plane/Cargo.toml` from `=0.1.4` to `=0.4.0`, refreshed
  `Cargo.lock`, moved `migrations!` to module scope in `src/app.rs`, and
  renamed `AnyTransaction` to `Transaction` across all 99 migrations (190
  occurrences). No other breaking patterns (`419`, validation `one_of`,
  `Ulid`, `TypesenseEngine`, `sqlx`, `load_where`) existed in the app.
  Verified: fmt/clippy/check clean, 321 lib tests pass, `make ci` passes on
  the SSD target (474 total, docs 52 pages, secret scan 626 files), release
  build via watchdog 2m41s, `/tmp/stratus-control-plane` restarted detached;
  `/up` 200, API with probe token 200, CSRF mismatch 403 with
  `x-csrf-error: token-mismatch`, dashboard login + `/tokens`/`/usage`/
  `/schedules` 200, token create/delete probe cleaned (reuse 401), staging
  HTTP/HTTPS 200, 6 pods, 0 Jobs, disk ~3.2 GiB. Tests unchanged (321
  control-plane / 474 total); docs/07/19 updated.
- **Loop 776 shipped:** ralph clean no-candidate exit. The prompt now tells a
  blocked iteration to edit no files and reply `NO_UNBLOCKED_CANDIDATES`;
  `scripts/ralph.sh` exits 0 cleanly when the sentinel is present and `HEAD`
  plus the tree are unchanged (still exits 1 on sentinel-with-changes or a
  silent no-commit). Verified with fake binaries in a throwaway repo; the
  loop-775 test's appended `docs/08` note was reverted. `docs/09` documents
  the sentinel; `docs/19` regenerated (413 entries).
- **Loop 775 shipped:** local release-candidate gate and verification index
  refresh (`docs/23` section 8 item 2 closed). `make doctor` passed (6 pods,
  0 Jobs, port-forwards, control plane, staging/production/ws 200, tree clean);
  `make docs-check` passed (5 tests, 51 pages, deterministic); `make ci` passed
  with the external CI target (37 domain, 321 control-plane, 31 operator = 474
  total, 33 gateway, 14 api-client, 5 Rust client, 10 secrets, 9 Go provider
  unit tests). `scripts/ci-local.sh` now also runs the Terraform provider step
  from the workflow (gofmt, go vet, go test, provider-release linux_amd64).
  Regenerated `docs/19` through loop 775 (412 entries). Live cleanup: production
  0/0, 6 pods, 0 Jobs, disk ~4.3 GB; 16 commits pushed to `origin/main`.
- **Loop 774 shipped:** second-cluster disaster recovery drill with a real registry (`docs/23` section 4 closed; `docs/27`/`docs/36`/`docs/12`/`docs/10` updated). Added `scripts/rehearse-disaster-recovery.sh` / `make dr-rehearsal` and a `bash -n` check in `make ci`/CI. The script backs up the dev control-plane Postgres (checksum verified), pushes the four first-party images, Postgres/Valkey, and a probe app to the dev Zot registry, creates a throwaway kind cluster (`stratus-dr`) with containerd configured for Zot and no global context change, restores the dump into a fresh database (49 public tables), installs the chart from Zot (migrate init container reports `No pending migrations found.`), restores APP_KEY/sealing key into the release Secret and restarts control-plane/operator, verifies token auth and `POST /api/maintenance/secrets/reseal` dry-run `unopenable=[]` over 6 sealed snapshots, then creates `dr-probe` on the restored `siren` app, deploys the probe image from Zot, checks a sealed env value decrypted into the pod, and serves `dr-probe.dr.local` through the DR gateway (**200**). Cleaned up cluster, Zot tags, backup, local images, host infra image cache, and manual test repo; global context `kind-stratus`, 6 pods, 0 Jobs, health/staging HTTP+HTTPS **200**, disk **~4.3 GiB** free after cleanup; no Rust rebuild; tests unchanged 321 control-plane / 474 total).
- **Loop 773 shipped:** versioned docs site and per-release changelog
  (`docs/23` section 7 item closed; `docs/10` cross-cutting row). Added
  `scripts/docs-site.py` (stdlib-only renderer for every `docs/**/*.md` page,
  `README`/community files, `CHANGELOG.md` as a per-release changelog page,
  `docs/18` release notes, auto-linked headings/tables/lists/code/quotes,
  relative link rewriting, repo links to GitHub, sidebar nav, landing page,
  merged `versions.json` + root version index, versioned `site-manifest.json`
  with page checksums, deterministic zero-mtime `stratus-docs-<version>.tar.gz`)
  and `scripts/test-docs-site.py` (5 offline tests: rendering/links/changelog,
  deterministic archive, broken link and broken anchor detection, versions
  merge). Added `make docs-site`/`make docs-check`, wired `docs-site.py --check`
  + tests into `make ci`, `scripts/ci-local.sh`, and `.github/workflows/ci.yml`.
  `scripts/chart-publish.sh` builds and attaches the docs archive; the release
  manifest classifies it as `docs`. Also fixed `scripts/test-secret-scan.py`
  fixture literals that were tripping its own scan (release packaging now
  passes the scan over 622 files).
  Verified locally: `make docs-check` → 51 pages, 52 links verified, archive
  deterministic (575,096 bytes); served `dist/docs` over HTTP on 127.0.0.1:8090
  (root/versions/0.1.0 home/12-first-install/changelog/ADR all 200, changelog
  `Release v0.1.0`, versions.json latest `0.1.0`); `release-artifacts.py`
  bundled the docs artifact with manifest kind `docs`, `SHA256SUMS` verified,
  5-file release tarball; `shasum` OK. Probe dirs removed. No Rust rebuild;
  tests unchanged (321 control-plane / 474 total) + 5 docs-site tests + 6
  secret-scan tests; 6 pods, 0 Jobs, health/staging/HTTPS 200, disk ~4.5 GiB.
- **Loop 772 shipped:** environment-level compute attribution (`docs/23`
  section 5 item closed; `docs/31` v0.2 item). `GET /api/usage/environments`
  (+ `/usage/environments/export` CSV, CLI `usage-environments`, MCP
  `get_environment_usage` + `stratus://usage/environments`, dashboard `/usage`
  table, OpenAPI/client/llms.txt) joins hourly `compute` buckets
  (`environment/{slug}` replica-seconds) with API requests from
  environment-scoped tokens and reports the rest as
  `unattributed_api_requests`, with explicit boundary strings and
  organization/application/environment filters. Verified live: staging
  `7200.0` replica-seconds + 3 env-token requests, 1941 unattributed, filtered
  staging 3 requests / 0 unattributed, CSV + CLI + MCP + dashboard props all
  matched; probe tokens/usage/audit rows cleaned; 6 pods, 0 Jobs,
  health/staging/HTTPS 200, disk ~3.8 GiB. Tests **321** control-plane (474
  total); client 242 models / 362 methods.
- **Loop 771 shipped:** v0.1 → v0.2 upgrade rehearsal (`docs/23` section 2
  item closed). Added `scripts/rehearse-upgrade.sh` / `make upgrade-rehearsal`:
  applies chart CRDs server-side, installs a throwaway `upgrade-probe` release
  at chart 0.1.0 against `stratus_upgrade`, seeds org/app/token/org secret,
  backs up and restores the DB (`backup-control-plane.sh`, 47 tables), retags
  the local kind images `v0.2`, and upgrades a temporary 0.2.0 chart copy.
  Phase A (no pending migrations) logged `No pending migrations found.`,
  preserved keys/data, and `helm rollback 1` restored the old pods; phase B
  (simulated pending migration `clusters.edge_namespace`) logged `1 migration
  ran.`, recreated the column, and rollback left the migrated column in place
  (forward-only rule). Tightened `docs/28` (CRD apply before upgrade, init
  container no-op/run output, key preservation, rollback matrix, rehearsal
  section), `docs/12`, `docs/10`, `docs/23`. Caveat: dev local kind images are
  the loop-629 binary (80 migrations, no `/llms.txt`), so one pending migration
  was simulated; build current Linux images before the real v0.2 release
  rehearsal. No Rust rebuild; tests unchanged (318 control-plane / 471 total);
  cleanup left 6 pods, 0 Jobs, health/staging/HTTPS 200, disk ~3.8 GiB.
- **Loop 770 shipped:** release supply-chain artifacts (`docs/23` section 1
  bullet closed). Added `scripts/secret-scan.py` (tracked-file scan with
  redacted JSON report, placeholder/fixture allowlists, non-zero exit on
  findings), `scripts/release-artifacts.py` (runs SBOM + secret scan, copies
  artifacts, writes `release-manifest.json` and `SHA256SUMS`, builds
  `stratus-<version>-release.tar.gz`, aborts on any finding), and
  `scripts/test-secret-scan.py` (6 offline tests). `scripts/chart-publish.sh`
  attaches the artifacts in `dist/` before pushing; the provider release
  workflow uses the same packaging for its draft release; CI (`ci.yml`,
  `images.yml`) and `make ci` run the scan and tests; `make secret-scan` added.
  Fixed `scripts/sbom.py` to accept absolute output paths and made
  `skipped_path` deterministic. Docs 06/10/12/20/23/26, chart README, and
  docs/07 updated. Verified against probe Zot on `127.0.0.1:5051`: SBOM 802
  components, scan clean over 618 files, manifest 3 artifacts, 5-file bundle,
  chart pushed/read back `stratus/stratus:0.1.0`, `shasum -a 256 -c` OK;
  probe container, `dist/`, and dev Zot restored (stopped); 6 pods, 0 Jobs,
  health/staging/HTTPS 200, disk ~3.8 GB. No Rust rebuild; Rust tests unchanged
  (318 control-plane / 471 total).
- **Loop 769 shipped:** image digest pinning and upgrade-path docs (`docs/23`
  section 1 bullet closed). Added a `stratus.image` helper and `digest` values
  for all four first-party components (`image.digest`,
  `gateway.image.digest`, `operator.image.digest`,
  `operator.wakeProxyImage.digest`; `sha256:<64 hex>`, overrides tag and
  renders `repository@digest`, validated by template and schema). Updated
  `deploy/install/k3s.sh` digest env vars, `scripts/chart-check.sh` (distinct
  digest-pinned render asserted for control plane + migrate init, gateway,
  operator, wake-proxy env, plus malformed-digest rejection), chart README,
  `docs/12`, `docs/28`, and `docs/10`. Verified live on kind: pushed the four
  local images to Zot, installed throwaway release `digest-probe` pinned by
  digest; init/control-plane/gateway pod `imageID` matched the exact digests,
  migrations 80 ran, `/up` 200, `/api/health` 200, gateway `/healthz` 200;
  standalone operator and wake-proxy pods pulled with matching digest
  `imageID`. Release, namespace, probe DB, local image tags, and four probe
  repos removed (catalog back to `siren` + `stratus/rust`); 6 pods, 0 Jobs,
  staging/HTTPS 200, doctor green, disk ~5.9 GB. No Rust rebuild; tests
  unchanged (318 control-plane / 471 total).
- **Loop 768 shipped:** credential lifecycle audit coverage (`docs/23`
  section 3 closed). Added `token.expired_rejected` (primary expiry and
  rotation-overlap expiry; explicit 401), `token.rotation_pruned`, canonical
  single writer `database.user_*` (removed duplicate `database_user.*`
  service rows and handler duplicates), secret-free `deployment.hook_rotated`
  metadata (previously leaked the hook URL/token), audit-subscription
  `clients`/`has_secret`/`secret_changed`/`secret_set` plus real secret
  clearing (`Sometimes<Option<String>>`), user/SCIM delete bound-token
  revocation with `revoked_tokens`, `user.password_reset_requested`,
  `application.deleted`/`organization.deleted`, `bucket.created`
  `credentials_set`, provider `replaced` flag, `secrets.resealed`, and
  dashboard org-secret replication parity. Verified live on kind: expired and
  rotation-expired tokens **401** + audit rows; prune command cleared 1 hash
  and audited; production hook rotate/revoke hid the token and restored
  disabled; audit-subscription secret set/rotate/clear/delete flags; user
  password update, delete revoked 1 bound token (old token **401**);
  invitation, bucket/app/org delete, org secret set/remove, reseal, and
  database user create/rotate/delete each wrote exactly one canonical row
  (legacy `database_user.*` absent). Probe resources, throwaway database, and
  audit rows removed. Tests **318** control-plane (471 total); control plane
  rebuilt with the watchdog and restarted detached; 6 pods, 0 Jobs, staging
  HTTP/HTTPS 200, disk ~5.8 GB.
- **Loop 767 shipped:** break-glass admin procedure and sealing key rotation
  (`docs/36-operations-runbook.md` sections 6-7, `docs/23` checked, linked from
  docs 15/24/26/28). The rehearsal surfaced and fixed three gaps: password
  login now stores `SESSION_VERSION_KEY` (previously "sign out everywhere" or
  any credential bump made password login loop back to `/login`); admin,
  self-service, and email password resets bump `session_version` (admin resets
  audit `user.password_updated`) so old sessions are revoked; and deployment
  snapshots use the shared crate's `key_materials()` so the mounted
  `STRATUS_SECRET_KEY_FILE` and previous-key file/env rotate snapshots too.
  Verified live: throwaway user member 403 → owner 200, sign-out-everywhere
  then login 200, admin reset revoked old session/audit row, forgot-password
  email link reset (audit `user.password_reset` version 5), shared dashboard
  password 200, SQL promotion live without re-login, SQL-minted unbound
  `read,admin` token 200; key rotation K0 → K1 → K0 with previous key moved 12
  CR values + 6 snapshots each way, every post-apply dry run 0, staging
  HTTP/HTTPS 200, operator decrypt errors 0, original key restored. Control
  plane rebuilt/restarted detached; operator restarted detached; probe user 45,
  memberships, password resets, tokens, audit rows, and temp keys removed.
  Also fixed two pre-existing control-plane clippy findings (`commands.rs`
  needless update, `token_admission.rs` boxed `Admission` fields). Tests
  **315** control-plane (468 total), secrets 10; 6 pods, 0 Jobs, disk ~6.0 GB.
- **Loop 766 shipped:** organization webhook delivery retry. `DeliveryOwner`
  classification in `services/notifications.rs`; `retry_notification`
  authorizes organization events (organization.*, api_usage.spike,
  organization-owned token.expiry_alert) with `organization:manage` and
  application events with application write, and `notifications::retry`
  preserves the original application/event metadata (it previously stored
  `application=unknown` from payloads without an `application` field).
  Organization dashboard retries redirect to `/notifications`. Verified live:
  failed org test delivery 89 retried after listener restart → delivery 94
  `application=local event=organization.test delivered attempts=1 code=200`;
  probe rows/audit cleaned, URLs null restored. Docs 36/07/19 updated. Control
  plane rebuilt/restarted detached; tests **313** control-plane (466 total);
  6 pods, 0 Jobs, health/staging/HTTPS 200, disk ~5.9 GB.
- **Loop 765 shipped:** operations runbook rehearsals. Added
  `docs/36-operations-runbook.md` (detection, live-rehearsed behavior, recovery
  steps and post-state for Postgres down, operator down, gateway down, webhook
  endpoint down, and disk full) and linked it from `docs/23` (checked),
  `docs/29`, `docs/19`, and `README.md`. Verified live on kind, restoring after
  each: Postgres scaled to 0 gave API 500/staging 500 (Siren's `siren` database
  shares the instance) and recovered to health 200/staging 200; operator down
  left a throwaway `Environment` CR with no Deployment and `make doctor`
  `FAIL no operator process`, then detached restart reconciled it in ~2 s;
  gateway 0 gave edge `000` with API health 200 and recovered HTTP/HTTPS 200
  after scale-up and port-forward restart; webhook endpoint down failed after
  3 attempts (`Connection refused`) and recovered via new org test and
  application retry (new delivered delivery id); isolated 16 MiB tmpfs on the
  kind node hit `No space left on device` and recovered to 0% with node root
  unchanged at 5.5 GiB free, DiskPressure false, API/staging 200. Found gap:
  organization-scoped deliveries 404 `application not found` on retry
  (handler expects app slug) — documented in the runbook and set as next
  candidate. Restored missing dev `/tmp/stratus-key` from `.dev/env` before
  restarting the operator. No Rust rebuild; tests unchanged (311 control-plane
  / 464 total); 6 default pods, 0 Jobs, production 0, staging 1, staging/HTTPS
  200, disk ~6.1 GB.
- **Loop 764 shipped:** per-cluster capacity plan. Added
  `docs/35-capacity-plan.md` and `scripts/capacity-plan.py` (live `kubectl`
  allocatable/active-request/PVC inventory, control-plane app/environment/
  preview/resource counts, `/metrics` Postgres connection headroom, target
  plan checks, `--plan-only` offline mode, JSON, `make capacity-plan`), with
  offline tests in `scripts/test-capacity-plan.py` wired into `make ci` and
  the CI shell job, and docs updates (14/23/30/31/README). Live on kind:
  allocatable 10 CPU / 7.82Gi / 110 pods, current 0.95 CPU / 290Mi / 18 pods
  / 8Gi PVC (3/3 bound), counts apps=1 environments=2 previews=1, Postgres
  11.0/100 saturation 0.11 replica budget 8, headroom 7.05 CPU / 5.97Gi / 70
  pods → 47 additional environments or previews (memory-limited; 15 with
  branch DB); target 4 apps/10 envs/5 previews+DB fits at 3.25 CPU/3.88Gi/
  31 pods/21Gi. Offline tests 7 passed; no Rust rebuild; tests unchanged
  (311 control-plane / 464 total); 6 pods, 0 Jobs, disk ~6.1 GB.
- **Loop 763 shipped:** fleet load-test rehearsal and per-token concurrency
  fix. Added `scripts/fleet-rehearsal.py` (simulated fleet concurrent reads
  with latency/throughput and per-token/client attribution checks, concurrent
  budget exhaustion, approval storm with human approve/bulk reject and
  single-use/skip checks, cleanup on success or failure) plus offline
  `scripts/test-fleet-rehearsal.py` in `make ci`, `make load-fleet`, and
  docs 07/09/14/23/31/tests-load. The first live run exposed lost token
  budget counters (expected 6, got 5) and duplicate usage buckets under
  concurrency; fixed with transaction row-locked admission in
  `services/token_admission.rs`, atomic usage upsert on unique
  `(token_id, client, period_start)`, and migration `2027_03_19`.
  Verified live after rebuild/restart/migrate: 48/48 `200` at 1,476 req/s
  p50 7.3ms p95 8.6ms p99 8.8ms, attribution 8/8, budget 3 admitted/2 denied,
  storm 6 with 1 approved/5 rejected/agent blocked/single use ok, 21/21 probe
  tokens cleaned; probe approvals and usage rows removed (0 approvals, 56
  usage rows, no `load-*` tokens); 6 pods, 0 Jobs, disk ~6.1 GB.
- **Loop 762 shipped:** control-plane Postgres connection saturation.
  `/metrics` now reports `stratus_postgres_connections_used` (client backends
  from `pg_stat_activity`), `stratus_postgres_connections_max`
  (`max_connections`), and `stratus_postgres_connection_saturation` (ratio);
  the chart PrometheusRule adds `StratusPostgresConnectionSaturation` with
  `metrics.prometheusRule.postgresConnectionSaturationThreshold` (default
  `0.8`, `for: 10m`, warning). Unit tests cover zero-max handling and rendered
  lines; docs/32 and the chart README updated. Verified live on kind:
  `/metrics` returned used 3 / max 100 / saturation 0.0300 (matching a direct
  `psql` query of 4 including that transient connection and max 100), the rule
  rendered at both defaults and a 0.9 override, `make chart-check` passed,
  staging/HTTPS 200, 6 pods, 0 Jobs, disk ~6.1 GB. Control plane rebuilt and
  restarted detached.
- **Loop 761 shipped:** control-plane Postgres backup and restore.
  `scripts/backup-control-plane.sh backup|restore` dumps/restores through
  `kubectl exec` (deployment or CNPG pod, overridable `--namespace`/`--pod`)
  or local `pg_dump`/`psql` via `--url`/`STRATUS_CONTROL_PLANE_DATABASE_URL`,
  writes mode-0600 plain SQL with `--clean --if-exists` plus a `.sha256`
  sidecar, creates a missing restore database, refuses an existing one without
  `--force`, and stops on SQL error. `make backup-control-plane`, `/backups`
  ignored, offline tests in `scripts/test-backup-control-plane.sh` run in
  `make ci`. Verified live on kind: 962,166-byte dump, restore into
  `stratus_restore_check` (49 public tables; orgs/apps/envs/migrations
  `1/1/3/98` matched source), second restore refused without `--force`, scratch
  dropped and probe dump removed. Docs 12/23/27/28 updated; no Rust rebuild;
  tests unchanged (309 control-plane / 462 total); 6 pods, 0 Jobs, disk
  ~5.4 GB.
- **Loop 760 shipped:** kubelet pids-limit preflight. `scripts/preflight.sh`
  reads each node's `podPidsLimit` from `/proxy/configz` and reports ok (a
  positive limit), warns when unlimited, or warns when configz is unreadable;
  the k3s runbook now installs with `--kubelet-arg pod-max-pids=512` and shows
  the `/etc/rancher/k3s/config.yaml` form for existing installs. ADR-0003 and
  docs/10 updated. Verified live on kind: `make preflight` warned
  `podPidsLimit=-1` (3 warnings total), a stubbed `podPidsLimit=512` showed
  ok, and an unreadable configz warned; `bash -n` clean. No Rust rebuild
  needed; tests unchanged (309 control-plane / 462 total).
- **Loop 759 shipped:** stopped ralph iterations from hanging on tracked
  background jobs. The prompt now requires `nohup ... >log 2>&1 &` for
  long-lived services (control plane, port-forwards, MCP, operator); docs/09
  records the rule. The first live ralph run committed loop 758 and then
  blocked on three background jobs; the client was killed and the services
  restarted detached (health 200, staging 200, 6 pods).
- **Loop 758 shipped:** admission-time image verification. The chart gains
  opt-in `isolation.imagePolicy` (`enabled`, `requireDigest`,
  `allowedPrefixes`), rendering a `ValidatingAdmissionPolicy` + binding that
  matches Stratus tenant pods (application/canary/preview and build, command,
  deploy-command, post-deploy) and checks regular/init/ephemeral container
  images, failing closed. Command and deploy-command Job pod templates now
  carry `stratus.dev/component` and environment labels so admission can select
  them. `make chart-check` renders the new variant; enabling with no rule
  fails render. Verified live on kind: allowlisted `siren:linux` and unlabelled
  pods admitted; labelled `nginx`, bad init container, tag-only image, and
  short digest denied with policy messages; staging command Job pod carried
  the new labels and was cleaned up. Control plane rebuilt/restarted; tests
  **309** control-plane (462 total); staging 200, 0 Jobs, disk ~5.3 GB.
- **Loop 754 shipped:** verification index refresh. Regenerated
  docs/19 from the docs/07 loop headings through loop 753 with corrected line
  numbers, and corrected the docs/17 environment-variable total to 213. No
  code changed; this is the 75%-context stop point.
- **Loop 753 shipped:** Terraform deployment/doctor data sources. Added
  deployment lookup (image/digest/commit/status/timestamps/failure) and
  environment doctor counts; live data-source test read deployment 249 and
  staging doctor successfully.
- **Loop 752 shipped:** Terraform `stratus_reverb` resource. Attaches managed
  WebSockets by environment with host/replicas/origin hosts, reports state,
  updates in place, and detaches on destroy; live acceptance attached Reverb
  to the probe environment and cleaned up.
- **Loop 751 shipped:** Terraform environment-secret data sources. Added
  non-secret variable map, environment secret key names, and organization
  secret key names; live acceptance read empty env config and the shared org
  key, then cleaned up.
- **Loop 750 shipped:** Terraform token/organization data sources. Added a
  token summary lookup (never plaintext) and expanded the organization data
  source to quotas, alerts, retention, and API policy; live acceptance read the
  probe token/org with expected values and cleaned up.
- **Loop 749 shipped:** Terraform organization secret + cleanup. Added
  `stratus_organization_secret` (write-only, merge/rotate, key-presence read,
  import, delete); live acceptance found and fixed organization deletion
  leaving `org-<slug>-secrets` behind. Rebuilt/restarted the control plane;
  verified no orphan Secret or tfprobe rows, 0 Jobs/6 pods.
- **Loop 748 shipped:** Terraform managed-resource data sources. Added
  database/cache/queue/bucket lookups with specs, endpoints, readiness, and
  policy fields; live acceptance resolved the probe resources and cleaned up.
- **Loop 747 shipped:** Terraform cluster/domain/preview data sources. Added
  read-only lookups for registered clusters, domains, and previews; the live
  acceptance test resolved the probe cluster/domain/preview and cleaned them
  up. Provider/client tests and both acceptance tests passed (11 total).
- **Loop 746 shipped:** Terraform `stratus_organization` resource. Manages
  tenant name/slug, quotas, rolling caps, alerts, export bucket, API allowlist/
  budget, and audit retention; updates in place, imports by slug, and refuses
  delete while applications remain. Live acceptance created/updated/imported/
  destroyed `tfprobe-org`; no org/app/cluster rows remained.
- **Loop 745 shipped:** Terraform `stratus_cluster` resource. Registers
  clusters with sealed kubeconfig and edge metadata; imports by name and
  deletes the registration. Live acceptance registered `tfprobe-cluster` with
  the dev kubeconfig, imported it, and destroyed it; no cluster rows remained.
- **Loop 744 shipped:** Terraform env variables/secrets. Added
  `stratus_environment_variable` (merge, reveal-read, import, delete) and
  `stratus_environment_secret` (write-only sensitive value, key-presence read,
  delete). Live acceptance created/changed/imported/deleted
  `TF_PROBE_VAR`/`TF_PROBE_SECRET`; no tfprobe resources or secrets remained.
- **Loop 743 shipped:** Terraform `stratus_preview` resource. Manages PR
  previews (application/pull_request/environment replace; branch, host, image,
  replicas, scale-to-zero, sleep timeout, database branching), computes
  id/status, and destroys the preview/environment. Verified live through the
  acceptance stack; no tfprobe rows remained, only Siren's existing PR 7
  preview.
- **Loop 742 shipped:** Terraform `stratus_token` resource. Creates scoped
  tokens with actor/budget/approval/client/IP/rate policy, keeps plaintext
  sensitive in state (no import, since the API returns it once), updates policy
  in place, and revokes on destroy. Verified with client path tests and a live
  acceptance create/rename/destroy; no `tfprobe-token*` rows remained.
- **Loop 741 shipped:** Terraform application settings + import fix. The
  resource manages notification URL/email/Slack/secret, log drain, root
  directory, preview DB branching, BuildKit address, and traffic/wake alert
  thresholds; the data source exposes non-secret fields. Application import
  now seeds slug as well as id, fixing lookup after import. Verified with
  `go vet`, 8 provider/client unit tests + 2 acceptance, and a live
  apply/update/import/destroy run with rotated settings/secrets; dev stack
  returned to 6 pods/0 Jobs.
- **Loop 740 shipped:** Terraform `stratus_domain` resource. Manages custom
  hostnames per environment (`environment`/`hostname` replace on change),
  exposes `id`/`kind`/`status`, imports as `<environment>/<hostname>`, and
  deletes via the domain API. Client path coverage plus the live acceptance
  test created, imported, and destroyed `tfprobe.example.test`; 0 domains and
  0 tfprobe rows remained, 0 Jobs, dev stack healthy. Go tests 7 unit + 2
  acceptance.
- **Loop 739 shipped:** Terraform `stratus_application` approval webhook
  fields: optional `approval_webhook_url` and sensitive write-only
  `approval_webhook_secret` (unset/empty clears; reads preserve the secret);
  the application data source exposes the URL. Unit tests cover setting and
  clearing patches. Live acceptance passed plus a manual `terraform
  apply/update/destroy` probe confirmed the URL and sealed `enc:v1:` secret in
  Postgres, rotation/resealing, and cleanup. Go tests 7 unit + 2 acceptance.
- **Loop 738 shipped:** BuildKit in the local-image install. The harness takes
  `STRATUS_INSTALL_BUILDKIT=1` (image/port overrides), reuses the kind-node
  image or loads it, enables the chart BuildKit Deployment, waits for rollout,
  and runs `buildctl debug workers`. Found and fixed a real chart bug: dropping
  ALL capabilities removed the bounding capabilities `newuidmap`/`newgidmap`
  need, so rootless BuildKit CrashLooped; the chart now adds back only
  `SETUID` and `SETGID`. Verified with registry + BuildKit: all deployments
  rolled out, health 200, `/v2/_catalog` 200, one worker listed, and a scratch
  Dockerfile built to a local output with `hello-buildkit`; cleanup left the
  dev release at 6 pods/0 Jobs. Docs/12/16/17/10/34 updated.
- **Loop 737 shipped:** Zot registry in the local-image install. The install
  harness accepts `STRATUS_INSTALL_REGISTRY=1` (with image/port overrides),
  loads the local Zot image into kind, enables the chart registry, and probes
  `/v2/_catalog`. Found and fixed a real chart bug: the registry ConfigMap's
  legacy `distributions` key is rejected by Zot v2 (pod CrashLooped); the chart
  now renders the minimal v2 config. Verified fresh install: control plane,
  gateway, and registry rolled out; health 200; `STRATUS_REGISTRY` pointed at
  the release registry; `/v2/_catalog` returned 200 `{"repositories":[]}`;
  47 tables/0 organizations. Cleanup removed release, namespace, database, and
  staged images; dev release stayed healthy. MCP rebuilt and restarted with
  loop 736's `update_application` fields (290 tools; both webhook fields
  present). BuildKit and a fresh host remain outside this harness.
- **Loop 736 shipped:** per-application approval webhooks. Applications can
  set `approval_webhook_url` and a sealed `approval_webhook_secret`; approval
  events (requested/decided/reminder/expired) prefer them and fall back to the
  organization webhook URL/secret (reminders now use the organization secret
  too). API validation/masking, dashboard form, CLI flags, MCP fields, OpenAPI,
  TS schema, and Rust client updated; migration `2027_03_18`. Verified live
  with a signed `approval.requested` + `approval.decided` pair to a local hook,
  then cleaned up; tests **309** control-plane (460 total).
- **Loop 735 shipped:** per-delivery retry dashboard view. `/notifications`
  lists webhook deliveries across every application for platform admins with
  application/status/event/days filters, pagination, links to each
  application's delivery log, and retry forms that return to the same view;
  linked from the dashboard header and Platform metrics page. Verified live
  with a seeded failed probe: filtered props/total, pagination, unauthenticated
  redirect, retry redirect to `/notifications`, local hook receipt, and a new
  delivered row (original stayed failed); probe rows removed. Frontend
  types/build clean; tests **308** control-plane (459 total).
- **Loop 703 shipped:** `CHANGELOG.md` generated from the last 400 commits,
  linked from README.
- **Loop 702 shipped:** `stratus fleet` one-screen overview (usage split,
  tokens, top client, approvals, spikes, expiring). Verified live; leftover
  probe tokens removed.
- **Loop 701 shipped:** `stratus://environments` resource and read-only
  `review_environments` prompt. Verified over HTTP.
- **Loop 700 shipped:** final deploy 249 from an environment-scoped agent
  token, staging URL 200, environment/actor-filtered usage, doctor and live
  checks green, production back at 0, disk 3.7 GB.
- **Loop 699 shipped:** `docs/17-environment-variables.md` (207 variables with
  their source files), linked from the interface reference.
- **Loop 698 shipped:** environment/actor usage filters. Meters the token's
  environment and accepts `environment`/`actor` on reports, series, and spikes
  (API/CLI/MCP). Verified live with a staging-scoped agent token.
- **Loop 697 shipped:** `docs/16-interface-reference.md` generated from
  OpenAPI + MCP (360 REST ops, 290 tools, 11 resources, 9 prompts).
- **Loop 696 shipped:** per-row Approve/Reject forms in the approval inbox
  (session + CSRF), alongside bulk actions.
- **Loop 695 shipped:** `GET /notifications` (status/application/event/limit),
  CLI `notification-deliveries`, MCP `stratus://notifications`, and
  `review_webhook_failures`. Verified live with seeded rows.
- **Loop 694 shipped:** `docs/15-architecture-and-threat-model.md` (planes,
  request path, secrets, agent threats, failure domains, extension points).
- **Loop 693 shipped:** full MCP approval loop. A pinned agent got 202,
  could not decide, a human approved, and `_approval` executed and consumed it
  with an `approval.consumed` audit naming the agent and digest.
- **Loop 692 shipped:** approval inbox application selector (with status/kind
  preserved) over the existing query. Verified live.
- **Loop 691 shipped:** `stratus://audit` resource and read-only
  `review_audit` prompt (denials/failures focus). Verified over HTTP.
- **Loop 690 shipped:** per-organization webhook secrets. A sealed write-only
  `webhook_secret` signs that organization's deliveries (falling back to the
  platform env), with CLI/MCP support. Verified live by recomputing the HMAC.
- **Loop 689 shipped:** `docs/14-agent-fleet-operations.md` runbook and the
  ADR-0010 implementation map, linked from README and docs/13.
- **Loop 688 shipped:** per-token IP allowlists. `allowed_ips` (addresses/CIDRs)
  rejects other callers with `403 token_ip_not_allowed`, audits the attempt,
  and is editable through API/CLI/MCP. Verified live with a spoofed header.
- **Loop 687 shipped:** handoff acceptance. Deployment 248 succeeded from an
  agent token, the staging URL returned 200, usage attributed 5 requests to
  the token/client, doctor passed, 6 pods/0 jobs/0 approvals, production
  scaled back to 0.
- **Loop 686 shipped:** README, docs/10, and docs/12 refreshed for the
  agent-fleet surface and current test/tool counts.
- **Loop 685 shipped:** `stratus://tokens` and `stratus://usage/api/series`
  resources plus a read-only `review_token_hygiene` prompt. Verified over HTTP.
- **Loop 684 shipped:** budget and spike alerts use the retrying delivery log
  (3 attempts, delivery rows, audit attempts/id). Verified live with a
  500/500/200 listener.
- **Loop 683 shipped:** approval inbox kind links (All/Deployments/Actions)
  that preserve the status tab. Verified live with one of each kind.
- **Loop 682 shipped:** audit subscription client filters. Subscriptions can
  route by `clients` patterns (empty/`*` all), with API/CLI/MCP support.
  Verified live: `probe-client/*` delivered, another client was skipped.
- **Loop 681 shipped:** usage page application selector. The page filters the
  API report/series by application alongside organization, carries both into
  CSV links, and 404s unknown slugs. Verified live.
- **Loop 680 shipped:** usage filters by application. Report, series, and
  spikes accept `application` (slug), CLI/MCP expose it, and unknown slugs are
  404. Verified live with a siren-scoped token.
- **Loop 679 shipped:** notification delivery retention.
  `notifications:prune` removes `notification_deliveries` past
  `STRATUS_NOTIFICATION_RETENTION_DAYS` (30) daily with dry run and audit.
  Verified live on a 40-day-old row.
- **Loop 678 shipped:** usage series and spike CSV exports. Both JSON
  endpoints have CSV twins, and CLI series/spikes accept `--output`.
  Verified live against the JSON data.
- **Loop 677 shipped:** usage bucket retention. `usage:prune` removes resource
  and API buckets past `STRATUS_USAGE_RETENTION_DAYS` (90) daily, with dry run
  and audit. Verified live on 100-day-old rows while current rows survived.
- **Loop 676 shipped:** token updates. `PATCH /tokens/{id}` changes scopes,
  budget (reset), approval policy, clients, rate limit, and expiry with a
  `token.updated` audit; CLI/MCP expose it. Verified live through several
  updates and enforcement checks (admin scope for destructive calls).
- **Loop 675 shipped:** approval kind and application filters. The list
  accepts `kind` and `application`, rows show kind, and CLI/MCP expose both.
  Verified live with one action and one deployment approval.
- **Loop 674 shipped:** audit client column and filter. Audit rows store the
  `X-Stratus-Client` value and `/api/audit-logs?client=` (plus CSV, CLI, MCP)
  filters on it. Verified live with `acme-bot/2.0`.
- **Loop 673 shipped:** CLI stops on a deployment awaiting approval instead of
  polling a queued row; it names the approval and signed link. Verified live:
  prompt return, human approval, then `succeeded`.
- **Loop 672 shipped:** dashboard fleet card. The landing page shows 24h
  requests split by agent/human, active tokens with the top client, and the
  spike count. Verified live against the usage numbers.
- **Loop 671 shipped:** webhook validation and test delivery. Invalid
  notification URLs get 422; `POST /organizations/{org}/webhook-test`, CLI
  `org-webhook-test`, and MCP `test_organization_webhook` send
  `organization.test` through the delivery log. Verified live.
- **Loop 670 shipped:** token expiry alerts for fleets. Expiring tokens send
  `token.expiry_alert` to the organization webhook (with the retrying delivery
  log) as well as email to the owner; `tokens:expiry-alerts` runs it on demand.
  Verified live with a one-day agent token.
- **Loop 669 shipped:** deployment approval end to end. An agent deploy queued
  deployment 244 with staging `requireApproval`, waited as `queued`, and ran
  to `succeeded` after a human approved; staging is back to no approval and
  the rollout is healthy.
- **Loop 668 shipped:** body-bound action approvals. `sha256(method|path|body)`
  means a payload change gets `409 approval_mismatch` and different bodies
  request different approvals. Verified live with `/metrics/prune` bodies.
- **Loop 667 shipped:** audit approved-action execution. Consuming a one-shot
  approval writes `approval.consumed` scoped to the executing token with the
  kind, digest, subject, and decider. Verified live on an agent retry.
- **Loop 666 shipped:** approval retry from CLI and MCP. Global
  `--approval`/`STRATUS_APPROVAL` and `_approval` tool arguments forward
  `X-Stratus-Approval`; a CLI 202 explains the exact retry. Verification found
  and fixed a confirm-header bypass of `require_approval` and a CLI delete
  that treated 202 as success.
- **Loop 665 shipped:** daily API usage series. `/api/usage/api/series`
  returns zero-filled UTC-day buckets with optional organization/token/client
  filters, the Usage page draws them, and CLI/MCP expose the data. Verified
  live: totals matched the report and filters isolated a probe token.
- **Loop 664 shipped:** approval reminders for every approval. `approvals:remind`
  covers deployment and action approvals, sends `approval.reminder` over the
  retrying webhook path plus email, and holds a 24h cooldown via audit.
  Verified live on a backdated action approval.
- **Loop 663 shipped:** per-token rate limits. `rate_limit_override` replaces
  the platform window for a token; rows show override and effective limit.
  Verified live at 2/minute while a sibling token kept the default.
- **Loop 662 shipped:** agent tokens cannot decide approvals. Single, bulk,
  and deployment approve/reject routes return `403 agent_cannot_decide` and
  audit the attempt; humans and signed links still decide. Verified live,
  including a signed no-session approval.
- **Loop 661 shipped:** Siren end-to-end regression with an agent deploy
  token. Deploy 243 succeeded in ~22s, the pod rolled out, `staging.siren.local`
  returned 200, and usage attributed all 13 requests to the agent token and
  `stratus-cli/0.1.0`; a headerless call was rejected by client binding.
- **Loop 660 shipped:** approval webhooks through the retrying delivery log.
  Three attempts with backoff, `NotificationDelivery` rows visible in the
  application history, redelivery via the existing retry endpoint, and
  attempts/delivery id in the audit row. Verified live with a 500/500/200
  listener.
- **Loop 659 shipped:** token inventory request counts. `/api/tokens`, the
  dashboard, and CSV export carry `requests_24h`/`requests_30d`; the CSV also
  gained `allowed_clients`, and CLI `tokens` shows a 24h/30d column. Verified
  live at 3/3.
- **Loop 658 shipped:** MCP fleet usage resources. `stratus://usage/api` and
  `stratus://usage/api/spikes` plus a read-only `review_fleet_usage` prompt;
  prompt numeric arguments now parse from strings. Verified over HTTP.
- **Loop 657 shipped:** organization API budget warnings. Crossing
  `usage_alert_threshold` percent of `api_request_budget` posts
  `organization.api_budget` once per window; a budget change resets the
  window and marker. Verified live: one warning at 2/4 (the 50% mark), none
  later in that window, and a fresh warning at 5/10 after raising the limit.
- **Loop 656 shipped:** approval inbox filters and pagination. `status`,
  `subject`, `limit`, and `offset` on the API; status tabs with counts on the
  dashboard; matching CLI/MCP arguments. Verified live: counts, filtered
  lists, and a one-row page agreed across clients.
- **Loop 655 shipped:** usage page organization scoping. One `scope()`
  helper feeds every usage endpoint and the dashboard page, the page gained an
  organization selector, and CSV links keep the filter. Verified live: a
  second organization's token appeared only under that organization.
- **Loop 654 shipped:** token client binding. `allowed_clients` pins a token
  to client names/prefixes; mismatches and missing headers get 403
  `client_not_allowed` and an audit row. Token rows, CSV, CLI, and OpenAPI
  expose it. Verified live: pinned token accepted `stratus-cli/*`, rejected
  `stratus-mcp/*` and no header.
- **Loop 653 shipped:** API usage spike alerts. `GET /api/usage/api/spikes`
  flags tokens at 3x their prior 7-day baseline (configurable floor), the
  hourly `usage:api-spikes` task posts `api_usage.spike` to the organization
  webhook with a 24h cooldown, and CLI/MCP expose the report. Verified live:
  a seeded token at ~12x delivered one signed webhook, the second run was
  suppressed.
- **Loop 652 shipped:** approval webhooks. `approval.requested`,
  `approval.decided`, and `approval.expired` POST to the organization's
  `notification_url` from a spawned task, with a signed no-login link, optional
  `STRATUS_APPROVAL_WEBHOOK_SECRET` HMAC, and delivery audit rows. Verified
  live against a local listener for both request and decision events.
- **Loop 651 shipped:** bulk approval decisions. `POST /api/approvals/bulk`
  decides many approvals with per-id skips, admin capability required; the
  dashboard inbox has checkboxes and bulk approve/reject, and CLI
  `approval-bulk` plus MCP `bulk_decide_approvals` use the same endpoint.
  Verified live: 3 rejected, 2 CLI-approved, 1 MCP-approved with a skipped
  missing id, and 2 dashboard decisions. Verification exposed that approval
  `202`s returned before rate limiting, budget counting, and metering; those
  now run before the destructive gate, so spammed approval requests are
  counted and limited.
- **Loop 650 shipped:** API usage attribution. An hourly `api_usage_records`
  bucket per token/client/actor powers `GET /api/usage/api`, CSV export, the
  dashboard table, CLI `usage-api`, MCP `get_api_usage`, and the generated
  client. Pricing is optional via `STRATUS_API_COST_MICROS_PER_1K_REQUESTS`.
  Verified live: 6 probe requests attributed to the right clients and actor.
- **Loop 649 shipped:** token rotation overlap. Rotating keeps the old hash
  valid for `STRATUS_TOKEN_ROTATION_GRACE_HOURS` (default 24), pruned daily by
  `tokens:prune-rotations`; rotate responses and token rows show the overlap
  expiry. Verified live: both hashes work, then the old one 401s.
- **Loop 648 shipped:** signed approval pages. Email links go to `/a/{id}`
  with an HMAC signature; the page and its decision POSTs work without a
  dashboard session and are CSRF-exempt because the signature is the
  capability. Dashboard routes are unchanged. Verified live without cookies.
- **Loop 647 shipped:** MCP approval resources and the `review_approvals`
  prompt. `stratus://approvals` plus per-approval URIs expose pending requests
  with digests; the prompt tells clients to summarize and not decide without an
  explicit human choice. Verified over HTTP.
- **Loop 646 shipped:** client attribution. `X-Stratus-Client` lands on the
  token (`last_used_client`) and in every audit event (`metadata.client`); the
  CLI, MCP, and dashboard sessions identify themselves. Token list, CSV,
  dashboard, OpenAPI, and the client expose the field. Verified live.
- **Loop 645 shipped:** organization API budgets. A rolling 30-day
  `api_request_budget` caps organization-scoped tokens with `429
  organization_budget_exhausted` and budget headers; platform tokens are
  exempt, and setting a budget resets the window. CLI, MCP, dashboard,
  OpenAPI, and client updated. Verified live with a budget of 3.
- **Loop 644 shipped:** `stratus mcp-config` prints Claude Code, Codex,
  Cursor, OpenCode, or generic JSON setup for the live install, resolving the
  MCP URL from `--url`/`STRATUS_MCP_URL`/`<api>/mcp` and noting a server
  profile. Unit-tested and verified per client.
- **Loop 643 shipped:** approval notifications. Approval creation records
  `approval.requested` (audit subscriptions/webhooks fire for both kinds),
  action approvals email the application's notification address with digest,
  deadline, and signed link, and the dashboard shows a pending-approval banner
  with an access-filtered count. Verified live via the audit log and the
  dashboard payload.
- **Loop 642 shipped:** MCP tool profiles. `STRATUS_MCP_PROFILE`/`--profile`
  selects `read` (read-only), `deploy` (read + deploy/rollback/cancel/canary/
  commands/preview-create/retry), or `admin` (all 284). `tools/list` is
  filtered, out-of-profile calls are refused, and `initialize` names the
  profile. Verified live per profile.
- **Loop 641 shipped:** action approvals. Agent tokens can set
  `require_approval`; a destructive action then returns `202
  approval_required` with an `approval_id` and a `sha256(method|path)` digest.
  After a human approves, the agent retries with `X-Stratus-Approval`; each
  approval executes once, and mismatch/reuse/expiry return typed `409`s.
  Approve/reject became kind-agnostic. Verified live end to end, including
  typed `approval_expired` after the deadline.
- **Loop 640 shipped:** digest-bound approvals. New `approvals` table and
  service (digest, expiry, requester, decision), HMAC-signed email links,
  approve/reject/amend/ask/expire flows, an every-five-minute expiry task, and
  dashboard list/detail pages. Deployment approval now verifies the digest
  before releasing. CLI and MCP expose list/detail/decide. Verified live with a
  throwaway app: awaiting approval, approve, reject, amend, ask, and expiry.
- **Loop 639 shipped:** capability scopes and budgets. Token scopes are a
  ladder (read < deploy < manage < admin; `write` ranks as admin for legacy
  tokens), enforced from method/path/effect with `403 insufficient_scope`;
  `budget_requests` caps lifetime requests with `429 budget_exhausted` and
  budget headers. Dashboard/CSV/OpenAPI/client/CLI/MCP updated. Verified live
  with deploy, manage, admin, and budget probes. `make ci` green at 291
  control-plane + 31 operator (434 total); `make doctor` green; 6 pods, 0 jobs,
  disk 7.3 GB.
- **Loop 638 shipped:** control-plane effect policy. Tokens carry `actor`
  (`human` default, `agent`); agent tokens get `428` plus a server-generated
  plan for destructive requests unless they confirm, and any bearer token can
  request a `200` plan with `X-Stratus-Dry-Run: true`. The classifier lives in
  `services/effects.rs`; the MCP server forwards confirm/dry-run and the CLI
  sends the confirm header when `STRATUS_CONFIRM=true`. Dashboard form, CSV,
  OpenAPI, and `token-create --actor` included. Verified live: 428, preview,
  confirm, and a human-token control case.
- **Loop 637 shipped:** agent discovery. Public `/llms.txt` names the live MCP
  URL/API/OpenAPI/dashboard, bearer auth, the first-deploy recipe, and safety
  rules; `docs/13-agent-quickstart.md` covers client setup, a safe deploy loop,
  and current limits. Verified live and unit-tested.
- **Loop 636 shipped:** MCP effect gates. All 281 tools carry read-only/
  destructive annotations; destructive tools require `confirm: true`, support
  `dry_run: true` plans, and strip `confirm` when the tool does not declare it.
  Verified live: annotations, blocked call, dry-run plan, and a forwarded
  confirmed call. The policy is in the MCP server; control-plane enforcement is
  next.
- **Loop 635 shipped:** remote MCP. `stratus-mcp --http`/`STRATUS_MCP_ADDR`
  serves Streamable HTTP at `POST /mcp` (single/batch JSON-RPC, 202 for
  notifications), validates the bearer against the control plane on every
  request, rejects unexpected Origins, and is stateless. Verified live: 281
  tools, `list_applications`, 401/403/405 behavior, batch + notification.
- **Loop 634 shipped:** ADR-0010, the agent-first interface and security model:
  agent-as-principal, autonomy ladder, effect-based gates, digest-bound
  approvals, write-only secrets, token budgets, audit attribution, curated
  tool profiles.
- **Loop 633 shipped:** bundled Postgres install. The harness supports
  `STRATUS_INSTALL_POSTGRES=bundled` (CNPG 1.31.0 via SSA; host pull + kind
  load because in-node ghcr pulls stalled). The test found and fixed a chart
  bug: bundled `DATABASE_URL` used the username as the password; a generated
  `<release>-postgres-credentials` Secret now feeds `initdb.secret` and the URL
  (preserved on upgrade). Verified: healthy CNPG cluster, 47 tables,
  `/api/health` database=true, gateway 200. Zot/BuildKit remain untested.
  Tests 281 control-plane + 31 operator (423 total).
- **Loop 632 shipped:** dedicated MySQL exporter user. The operator creates a
  `<db>-exporter` Secret (password + init SQL), mounts it at
  `/docker-entrypoint-initdb.d`, and gives `stratus_exporter` PROCESS,
  REPLICATION CLIENT, and SELECT on performance_schema; the sidecar uses it
  instead of root. Verified live: 2/2 containers, `mysql_up 1`, processlist and
  330 performance_schema rows as the user. Existing databases keep the old
  setup until recreated. Tests 281 control-plane + 31 operator (423 total).
- **Loop 631 shipped:** backup pod cleanup. Deleting backups/databases now
  removes orphaned completed Job pods by `job-name` (delete_for_database,
  single delete, verify). Verified live: one backup pod before delete, zero
  after cascade. Tests 281 control-plane + 31 operator (423 total).
- **Loop 630 shipped:** `make hosts`/`make hosts-check` (scripts/dev-hosts.sh)
  add/verify `/etc/hosts` entries and probe the gateway; docs/12 has the
  browser URL list. Tested against a temp hosts file.
- **Loop 629 shipped:** local install smoke test. `scripts/install-local-release.sh`
  (`make install-local`) builds images from prebuilt Linux binaries via
  `deploy/images/local`, loads them into kind, and installs a second release
  against external Postgres/Valkey with CNPG/Zot/BuildKit disabled. Verified:
  80 migrations (47 tables), control plane + gateway rolled out, gateway
  `/healthz` 200, `/api/health` 200 with the trusted host and `/` 302, dev
  release unaffected. Caveats: not published images, not CNPG/Zot/BuildKit,
  not a fresh node. Tests unchanged at 281 control-plane + 31 operator
  (423 total).
- **Loop 628 shipped:** MySQL version selection. The image tag follows
  `spec.version` (`8.0`/`8.4`, default 8.4; `STRATUS_MYSQL_IMAGE` still
  overrides) and the API rejects other versions. Verified live: `mysql-80`
  ran `mysql:8.0` (server 8.0.46) and 9.1 returned 422. Tests unchanged at 281
  control-plane + 31 operator (423 total).
- **Loop 627 shipped:** Postgres metrics. Managed Postgres Deployments gain a
  `prometheuscommunity/postgres-exporter` sidecar on 9187 and a `metrics`
  Service port, matching MySQL's 9104 exporter. Verified live: 2/2 containers,
  ports 5432/9187, `pg_up 1` with 484 series. Tests unchanged at 281
  control-plane + 31 operator (423 total).
- **Loop 626 shipped:** MySQL metrics. MySQL Deployments gain a
  `prom/mysqld-exporter` sidecar on 9104 (configurable image) and the Service a
  `metrics` port; any Prometheus can scrape it. Verified live: 2/2 containers,
  service ports 3306/9104, `mysql_up 1` and 466 status series. Exporter uses the
  in-pod root password; a dedicated user remains future work. Tests unchanged at
  281 control-plane + 31 operator (423 total).
- **Loop 625 shipped:** MySQL backups. On-demand `mysqldump` Jobs
  (`--single-transaction --no-tablespaces --routines --triggers`) write to
  `stratus-backups`; restore drops/recreates `stratus` as root and imports;
  verify imports into a `drill_*` database; clone provisions a new MySQL
  database and restores into it; scheduled backups render a `mysqldump` CronJob
  and clearing the schedule deletes it. PITR stays Postgres-only. Verified live:
  backup/download, restore after an extra row, verify (tables=1), clone with
  data, and schedule create/delete. Tests unchanged at 281 control-plane + 31
  operator (423 total).
- **Loop 624 shipped:** MySQL tuning. Slow queries read/reset
  `performance_schema.events_statements_summary_by_digest`; parameters expose a
  MySQL allowlist with bounds validation and `SET GLOBAL`; maintenance maps to
  `OPTIMIZE`/`ANALYZE TABLE` (all base tables when no table is given). The
  engine-aware dispatch keeps the Postgres behavior. Verified live: parameter
  read/set/reject, digest rows, reset, and ANALYZE `OK`. Tests 281 control-plane
  + 31 operator (423 total).
- **Loop 623 shipped:** MySQL stats, activity, terminate, and users. The stats
  service resolves the engine from the CR and runs `mysql` instead of `psql`;
  stats/tables/activity/KILL use information_schema/performance_schema, and
  user CRUD creates `name@%` grants on `stratus.*` with `ALTER USER` rotation
  and `DROP USER` (root inside the pod, credentials still in Secrets). Stats,
  tables, activity, terminate, and users no longer return 422; slow queries,
  parameters, maintenance, extensions, restore, promote, and backups stay
  Postgres-only. Verified live: accurate stats/tables, a `sleep(120)` session
  appeared in activity and was killed, read-only user SELECT worked while
  INSERT was denied, rotation invalidated the old password, and delete removed
  the login. Tests 280 control-plane + 31 operator (422 total).
- **Loop 622 shipped:** bundled MySQL provisioning. The operator renders a
  `mysql:8.4` Deployment (PVC at `/var/lib/mysql`, 3306, `mysqladmin` readiness,
  `MYSQL_*` env from the credentials Secret), skips WAL/HBA/basebackup/pg_dump/
  extensions/replicas, and emits an `mysql://` `DATABASE_URL`; Service,
  direct, and wake proxy use 3306. Create validates the engine (default version
  8.4) and rejects Postgres-only options; Postgres-only inspection endpoints,
  users, and backups return 422 for MySQL. Verified live: `mysql-probe` ran
  MySQL 8.4.13 with database `stratus`, correct URL, guards, and a clean
  delete. Tests 278 control-plane + 31 operator (420 total).
- **Loop 621 shipped:** ACME certificates. `deploy/helm/stratus` renders an
  optional ACME ClusterIssuer (`gateway.tls.acme.*`: HTTP-01 ingress class or
  DNS-01 Route53/Cloudflare credentials) and points
  `STRATUS_CERT_MANAGER_ISSUER` at it; `helm template`/lint cover HTTP-01,
  Route53, and Cloudflare variants. `issue_via_cert_manager` now ignores
  transient `Ready=False` reasons and only aborts on
  `Failed`/`Denied`/`InvalidRequest`, with a unit test. Verified live against
  Pebble with cert-manager 1.21.3: the hosted route issued
  `issuer=cert-manager:pebble`, the leaf was SAN `acme.siren.local` signed by
  the Pebble intermediate, the gateway served it over SNI, and Siren staging
  stayed 200. Cleanup restored `stratus-ca`. Tests 276 (417 total).
- **Loop 620 shipped:** cross-cluster route telemetry. `route_traffic::current()`
  scrapes every edge — the local `stratus-gateway:9090` proxy plus each
  registration's gateway in its `edge_namespace` through its kubeconfig — with
  a 3-second timeout and skip-on-failure, merging per-host counters by largest
  value. Routes API/page/CSV, canary analysis, alerts, and the sampler consume
  the merged map. Verified on a second kind cluster: 5 requests to
  `agg.siren.local` through the remote edge showed up as `requests=5,
  errors_5xx=5, cluster=alt`, `POST /routes/sample` sampled 6 hosts and stored
  the remote row, and local hosts kept their counters. Tests 275 (416 total).
- **Loop 619 shipped:** cluster health covers the edge. The health endpoint
  probes `gateway_url`/`healthz` (3s timeout) and reports gateway readiness,
  latency, and errors; the CLI prints it. Verified up (5ms) and down after
  scaling the remote gateway to zero. OpenAPI/client updated. Tests 272.
- **Loop 618 shipped:** egress enforcement proof on Calico. A kind cluster
  with the default CNI disabled and Calico v3.29.3 showed live enforcement of
  the DNS-only policy class (target and public egress time out, DNS still
  resolves) and the operator emitted `0.0.0.0/0 except 169.254.0.0/16` plus
  DNS rules with `STRATUS_BLOCK_METADATA=true`. Direct metadata denial is not
  reproducible on kind (no metadata service; link-local external IPs are
  rejected); shape plus class enforcement is the local proof. No code change.
- **Loop 617 shipped:** remote-edge TLS sync. `clusters.edge_namespace`
  (default `stratus-edge`), replication of `stratus-gateway-tls` and
  `stratus-gateway-certificates` on registration and on every certificate
  issue (internal CA and cert-manager paths), remote gateway auto-roll,
  `maintenance:sync-certificates`, and a `tls.certificatesSecret` mount in the
  gateway chart. Verified across two clusters: HTTPS through the remote edge
  returned 200 with SAN `tls-mc.siren.local`, while the local gateway 404'd.
  Tests 272.
- **Loop 616 shipped:** per-cluster edge gateway. `clusters.gateway_url`
  (API/CLI/MCP/OpenAPI/client), route rows with `cluster`/`gateway_url`, and a
  standalone `deploy/helm/gateway` chart (RBAC, Deployment, Service, optional
  TLS) for remote data-plane clusters. Verified across two clusters: the
  gateway installed in `stratus-alt` served the routed app (**200** nginx)
  while the local gateway returned 404, and the routes API showed the cluster
  and edge URL. TLS for a remote edge is provided by the operator. Tests 272.
- **Loop 615 shipped:** real second cluster. Installed kind v0.33.0, created
  `stratus-alt` (v1.32.2), applied the CRDs, ran a second operator against its
  kubeconfig, and registered it as `alt`. `remote-mc` (nginx non-root image)
  deployed there: CR/Secret/Deployment/pod ready, a routed command Job printed
  `cross-cluster-ok`, and a managed cache CR + Valkey pod ran and read back
  through the API. Dev cluster untouched; app delete cleaned the second
  cluster; registration, operator, and kind cluster removed afterwards. Edge
  still needs a per-cluster gateway. Tests 272.
- **Loop 614 shipped:** routed environments at the edge. The gateway already
  routes namespaced environments in its cluster; the control-plane route
  table/list/CSV and host→application lookup now iterate every registration,
  so routed hosts appear and certificate issuance resolves them. Verified by
  deploying a full Siren to `alt` with its own managed Postgres: routed
  commands ran migrations (9) and the seed, and `/up`, `/siren`, `/api/version`
  returned **200** over HTTP and HTTPS through the gateway. Remote clusters
  still need their own edge gateway. Tests 272.
- **Loop 613 shipped:** org-secret replication (created with the environment,
  re-replicated on change, replace semantics), cluster-scoped managed Reverb
  (CR/Deployment/variables, detach, orphan sweep), and cluster-scoped previews
  (CR, derived environment, branch jobs, update/delete). Verified live on
  `alt`: replicated `org-local-secrets`, `Reverb/full-mc-reverb` + Deployment,
  `Preview/full-mc-pr-7` + environment, status `ready`, host update, delete,
  and a clean app cascade. Previews/Reverb guards removed. Gateway URLs for
  routed Reverb remain local. Tests 272.
- **Loop 612 shipped:** multi-cluster managed resources. `ResourceScope` +
  locator route database/cache/queue/bucket/backup/user CRUD, stats, S3,
  dashboard pages, env logs/events/metrics, autoscale, usage, sampling,
  health alerts, and the log sink to the application's cluster. Verified live
  with `res-mc` on `alt`: Postgres and Valkey pods, PVCs, Secrets, backup Job
  and stats all in `multicluster-probe`; `default` clean; deleting the app
  removed everything after the backup-job cascade fix. Previews and Reverb
  still 422 for routed apps; organization shared secrets (`org-<slug>-secrets`)
  are still written only to `default`, so a routed environment that references
  them sees no values. Tests 272.
- **Loop 611 shipped:** Terraform `stratus_application.cluster`. Create,
  update (including unset → local), import, and destroy verified with real
  `terraform apply/plan/destroy` against `alt`. Go tests 6 + 2 acceptance.
- **Next pass candidates.**
  1. **Public install/publishing.** Local-image install is verified (loop 629),
     bundled Postgres through CNPG (loop 633), the bundled Zot registry (loop
     737, including the Zot v2 config fix), and BuildKit (loop 738, including
     the SETUID/SETGID bounding-capability fix). Publishing to ghcr needs an
     image-publishing decision (still an open decision in
     `docs/33-decision-log.md`), and a cold node needs a host.
  2. **Keyless cosign** (needs OIDC identity), **multi-node HA** (needs extra
     nodes and a Postgres HA operator), and **DNS-01 against a real provider**
     (needs DNS credentials with a test zone). Blocked on infrastructure.
  Practical rule: keep the dev context on `kind-stratus`, register test
  clusters through the API (sealed kubeconfig), run a second operator with
  that kubeconfig and `STRATUS_SECRET_KEY_FILE=/tmp/stratus-key`, and delete
  the cluster plus registration afterwards.
- **Dev control plane kubeconfig:** the control plane uses the ambient
  kubeconfig for local-cluster calls. Pin `KUBECONFIG` (or keep the `kind-stratus`
  context current) before starting it; switching the global context to a test
  cluster makes "local" operations target the wrong cluster.
- **Build discipline:** with ~8 GB free, build **one** binary per
  `STRATUS_TARGET_DIR` (watchdog, `CARGO_INCREMENTAL=0`), copy it to `/tmp`,
  and delete the target before the next build. Zot's data is on the external
  SSD; `docker pull 127.0.0.1:5050/stratus/rust:1.100-bookworm` restores the
  base image if the SSD was missing at boot.
- **Loop 609 shipped:** cluster registry (first multi-cluster slice). A
  `clusters` table keeps name/api URL/namespace plus a sealed kubeconfig
  (`enc:v1:` in Postgres); admin-only `GET/POST /clusters`,
  `DELETE /clusters/{name}`, `GET /clusters/{name}/health`; CLI `clusters`,
  `cluster-add`, `cluster-remove`, `cluster-health`; MCP `list_clusters`,
  `create_cluster`, `delete_cluster`, `cluster_health` (**281 tools**).
  Verified live: register `alt` (namespace `multicluster-probe`), health
  `ready=true v1.32.2`, CLI add/health/remove, delete → 404/empty. Deploy
  routing and OpenAPI remain for the next loop.
- **Loop 608 shipped:** digest-pinned image policy. Environments take
  `require_image_digest`; a deploy of an unpinned image returns 422 before
  queueing, and a digest-pinned image is accepted. Verified live (422 → 200 →
  policy off keeps 200). Surfaces: create/update, OpenAPI, CLI
  `env-update --require-image-digest`, MCP. Tests 269 control-plane. The first
  rebuild attempt exhausted the disk and stopped OrbStack; Zot was moved to
  the external SSD, the stack recovered, and the rebuild + verification then
  succeeded.
- **Loop 607 shipped:** SQS queue backend. Queues accept `backend: sqs` with
  `queue_url`, `region`, optional endpoint, and access keys (`<queue>-sqs`
  Secret); the operator injects the SQS env and credentials; autoscale, depth,
  history, and alerts dispatch to `GetQueueAttributes` (SigV4). Verified with a
  local stub: depth 65, autoscale to 4 workers (CR + Deployment), env refs,
  sample stored, 503 on denial, and full cleanup. CLI `queue-create --backend
  sqs ...`, MCP params, CRD/values updated. Tests **409**, MCP **277 tools**.
- **Loop 606 shipped:** provider release artifacts. `scripts/provider-release.py`
  builds per-platform zips, `SHA256SUMS`, and a protocol-6.0 registry manifest;
  a tag-triggered `Provider release` workflow opens a draft release. Verified
  locally: zip contents, `h1:` hashes matching Go's `dirhash`, and a filesystem
  mirror install (no `dev_overrides`) that ran `terraform apply` against
  `siren`. The workflow itself cannot run while Actions billing is blocked.
- **Loop 605 shipped:** Terraform data sources. `stratus_organization`
  (slug → numeric id), `stratus_application`, and `stratus_environment` read
  existing records; a new read-only acceptance test checks `siren`/`staging`
  and passes in 0.4 s. It caught a provider bug: `DataSourceData` was never
  set, so data sources had a nil client. Both acceptance tests pass together.
- **Loop 604 shipped:** managed-resource import and Go SBOM coverage.
  Databases, caches, queues, and buckets import with `<application>/<name>`;
  the acceptance test imports all five resources with `ImportStateVerify`
  (write-only fields ignored) and passes in 1.7 s. `scripts/sbom.py` now reads
  every `go.sum`: 802 components (711 Rust + 91 Go, `pkg:golang/...` purls with
  SHA-256 hashes).
- **Loop 603 shipped:** Terraform queues and environment import.
  `stratus_queue` (environment, queue_name, worker bounds, fifo, keep_awake,
  alert_depth, command) with in-place updates, and
  `terraform import stratus_environment.x app/env`. The acceptance test now
  applies the queue, updates `max_workers`, imports the environment with
  `ImportStateVerify`, and destroys everything (PASS, 1.5 s; queue CR, worker
  Deployment, and secrets all gone). Go tests: 6.
- **Loop 602 shipped:** Terraform managed resources. `stratus_database`,
  `stratus_cache`, and `stratus_bucket` create/read/update/delete; the
  acceptance test now applies an external database, an external cache, and a
  bucket alongside the app and environment, updates the branch and bucket
  region, and destroys everything (PASS, 0.9 s). Fixed two API gaps:
  `backup_schedule` on an external database now returns **422** instead of
  being silently dropped (the provider blocks it at plan time), and deleting
  an application now removes its `<resource>-env` Secrets (verified live).
  Go tests: 6 functions; Rust tests unchanged at 404.
- **Loop 601 shipped:** Terraform provider. `packages/terraform-provider`
  (Go 1.27.5, `terraform-plugin-framework` 1.19.0, ADR-0009) exposes
  `stratus_application` and `stratus_environment` over the JSON:API. The
  acceptance test ran real `terraform plan/apply/destroy` against this
  cluster: create, update (branch + build_commands), destroy, clean. Unit
  tests cover the client; `gofmt`/`go vet`/`go test` clean; CI has a
  `terraform-provider` job. Terraform 1.17.3 is in `~/.local/bin`.
- **Loop 600 shipped:** tenant egress policies. `STRATUS_BLOCK_METADATA=true`
  (chart `isolation.egress.blockMetadata`) makes the operator apply a
  per-environment NetworkPolicy (DNS to kube-system on 53, then
  `0.0.0.0/0` except `169.254.0.0/16`) and the control plane apply
  `stratus-{build,command}-egress`; disabling deletes them. Verified on kind:
  four environment policies with the right selector/rules while staging stayed
  200, a command created its policy, and removal cleaned all five. **kindnet
  does not enforce NetworkPolicy**, so denial itself needs Calico/Cilium.
  Tests **404**.
- **Loop 599 shipped:** automatic AWS ECR tokens. `PUT
  /environments/{env}/registry/ecr` signs `GetAuthorizationToken` (SigV4,
  service `ecr`), writes the docker login, and stores the keys in
  `<env>-ecr`; `maintenance:refresh-ecr [--dry-run]` plus an hourly `:35` task
  rewrites the login before the 12-hour token expires, audits success/failure,
  records the last error, deletes secrets that outlived their environment, and
  app deletion now removes the registry secrets. CLI `registry-ecr`, MCP
  `set_environment_registry_ecr`, OpenAPI, and the generated client (340
  methods / 272 typed) included. Verified against a local ECR stub: attach,
  dry run, refresh, failure (502/422), orphan cleanup, and delete cleanup.
  Tests **401**, MCP **277 tools**.
- **Loop 598 shipped:** tenant workload hardening. Application, canary,
  queue, scheduler, Reverb, command, and build pods run with
  `automountServiceAccountToken: false`; build and command containers get
  CPU/memory/ephemeral-storage requests and limits (`services/limits.rs`,
  chart `isolation.build.*` / `isolation.commands.*`). Verified live: staging
  rolled with no token mount and stayed 200; a real build ran capped; a
  command ran as uid 1000 without a token; and a 400 MB write was evicted
  under a 64 MiB ephemeral limit (override removed afterwards). Tests **393**.
- **Loop 597 shipped:** BuildKit under gVisor. With
  `STRATUS_BUILD_RUNTIME_CLASS=gvisor`, a real in-cluster git build Job ran for
  a throwaway app: pod `runtimeClassName=gvisor`, `/proc/version`
  `4.19.0-gvisor` in the build container, BuildKit pulled the base image from
  Zot, built, exported, and pushed
  `host.docker.internal:5050/gvisorprobe:manual-225@sha256:f8df73a0…`, recorded
  `stratus-commit: 0467205b…`, and the deploy-command Job completed. No code
  change was needed. Cleanup removed the app, its CR/workloads, the registry
  repository, and the override; baseline is 6 pods, 0 Jobs, staging/prod/HTTPS
  200. Also found the operator had exited unnoticed (stuck `health_checking`
  with no Deployment) and restarted it; `make doctor` now **fails** when no
  operator process is running (it only warned before), verified by killing and
  restarting it.
- **Loop 596 shipped:** real gVisor validation: runsc installed in the kind
  node, `RuntimeClass/gvisor` created, and a tenant command Job plus the
  staging app pod ran with `/proc/version` `4.19.0-gvisor` while staging
  stayed 200; the env override was then removed.
- **Loop 595 shipped:** gVisor tarball verified and installed in the dev kind
  node (`runsc` + shim + `gvisor-bin`), containerd configured with a `runsc`
  handler, and a probe pod confirmed the sandbox.
- **Loop 594 shipped:** ADR-0003 status update, docs, and the final gate.
- **Loop 593 shipped:** live RuntimeClass verification: a `stratus-runc`
  RuntimeClass reached the staging Deployment and a command Job, and cleared
  from the Deployment after the env vars were removed.
- **Loop 592 shipped:** chart `isolation.*` values, schema entry, README, and
  env wiring for both binaries.
- **Loop 591 shipped:** the operator stamps the tenant runtime class on app,
  canary, queue, scheduler, and Reverb pods.
- **Loop 590 shipped:** `STRATUS_BUILD_RUNTIME_CLASS` on build Jobs and
  `STRATUS_TENANT_RUNTIME_CLASS` on one-off command/scheduler Jobs, with
  trim/empty tests.
- **Loop 589 shipped:** final parity gate and handoff.
- **Loop 588 shipped:** live `/platform` verification (counts, checkpoint,
  rate limit) with a dashboard session.
- **Loop 587 shipped:** dashboard Platform metrics page mirroring the
  Prometheus gauges (apps/envs/previews, deployments by status, last success,
  audit checkpoint, queue depths, cache samples, rate limit) with a link from
  the applications page.
- **Loop 586 shipped:** parity pass handoff: dashboard audit checkpoint/verify
  and token rate-limit visibility verified with a dashboard session, CLI
  tokens table, and live API.
- **Loop 585 shipped:** live verification of `/audit?verify=1`, the
  checkpoint POST, and token rate fields in API/CLI/dashboard.
- **Loop 584 shipped:** token rate-limit visibility: `rate_limit_*` fields on
  the token API/OpenAPI model, dashboard token rows, and the CLI `tokens`
  table.
- **Loop 583 shipped:** audit page integrity panel: latest checkpoint, a
  create-checkpoint form, and an on-demand verify report (`?verify=1`).
- **Loop 582 shipped:** chart `values.schema.json` and the pass handoff.
- **Loop 581 shipped:** gateway/operator resource defaults and a
  no-audit-checkpoint alert.
- **Loop 580 shipped:** a gateway Grafana dashboard in the same ConfigMap.
- **Loop 579 shipped:** `make chart-check` / `scripts/chart-check.sh` renders
  default, hardened, external-dependency, and second-release variants, runs
  `helm lint`, and is wired into CI.
- **Loop 578 shipped:** final gate for observability/chart hardening: 249
  control-plane + 27 operator tests, clippy/fmt, `make doctor`, live
  `/metrics` (including the token guard), PDB lifecycle, and chart lint/render.
- **Loop 577 shipped:** metrics bearer-token guard verified live (401 without or
  with a wrong token, 200 with the configured value).
- **Loop 576 shipped:** live operator PDB check — staging scaled to 2 replicas
  created `staging` PDB (maxUnavailable 1), scaling back to 1 deleted it.
- **Loop 575 shipped:** the operator creates a PodDisruptionBudget for
  multi-replica (or autoscaled) environments and removes it when scaled back,
  with a builder test.
- **Loop 574 shipped:** pass handoff and final gate for observability/chart
  hardening.
- **Loop 573 shipped:** chart README and docs for metrics, dashboard, alerts,
  PDBs, NetworkPolicy, HPA, and common scheduling values.
- **Loop 572 shipped:** gateway ServiceMonitor plus gateway-down, gateway-5xx,
  and queue-backlog alerts.
- **Loop 571 shipped:** shared priorityClass/nodeSelector/tolerations and
  gateway/operator resource values.
- **Loop 570 shipped:** opt-in Grafana dashboard ConfigMap
  (`metrics.dashboard.enabled`).
- **Loop 569 shipped:** latest cache memory/keys/clients and queue-depth gauges
  from the sample tables.
- **Loop 568 shipped:** observability/chart docs and the first handoff entry.
- **Loop 567 shipped:** live `/metrics` verification (gauges, HTTP counters,
  audit checkpoint, rate-limit and build info), chart lint/render, and a
  server dry-run of PDBs/NetworkPolicy/HPA.
- **Loop 566 shipped:** release rebuild and `make dev` restart with the new
  `/metrics` endpoint.
- **Loop 565 shipped:** PDBs, opt-in NetworkPolicy, control-plane HPA,
  topology spread, and seccomp `RuntimeDefault` across the chart.
- **Loop 564 shipped:** ServiceMonitor, PrometheusRule alerts (down, 5xx ratio,
  stale audit checkpoint, stale deploys), and metrics values/token.
- **Loop 563 shipped:** HTTP request/status/duration/in-flight middleware and
  the Prometheus text renderer (apps, environments, previews, deployments,
  last success, audit checkpoint, audit rows, rate limit, build info).
- **Loop 562 shipped:** control-plane `/metrics` route outside API auth (open
  in-cluster, optional bearer) and its data model.
- **Loop 561 shipped:** in-process HTTP metrics service and middleware.
- **Loop 560 shipped:** pass handoff and final verification (below).
- **Loop 559 shipped:** live sweep: org allowlist 403/200, checkpoint verify,
  rate-limit 429 headers, `make doctor`, release restart.
- **Loop 558 shipped:** docs, chart values (security), and OpenAPI for the new
  surfaces; control-plane tests 248.
- **Loop 557 shipped:** audit checkpoint HTTP endpoints, daily 03:02 task,
  CLI `audit-checkpoint`/`audit-verify`, MCP tools, OpenAPI + generated client.
- **Loop 556 shipped:** tamper-evident audit checkpoints (migration, model,
  digest service, prune-safe forgetting, unit tests).
- **Loop 555 shipped:** organization API IP allowlists (CIDR parser, migration,
  middleware enforcement, model/API/CLI/MCP/dashboard).
- **Loop 554 shipped:** chart value `security.apiRateLimitPerMinute` and docs.
- **Loop 552 shipped:** audit checkpoint API handlers, daily task, scheduled-run
  entry, CLI/MCP commands, and OpenAPI paths.
- **Loop 551 shipped:** audit checkpoint migration/model and the chained digest
  service with prune-safe forgetting and tests.
- **Loop 550 shipped:** organization form field for the API IP allowlist;
  frontend types check.
- **Loop 549 shipped:** allowlist create/update validation, model field,
  OpenAPI schemas, and CLI/MCP flags.
- **Loop 548 shipped:** IP allowlist CIDR parser with IPv4/IPv6 tests and
  middleware enforcement for organization-scoped tokens.
- **Loop 547 shipped:** chart `security.apiRateLimitPerMinute` and env wiring.
- **Loop 546 shipped:** per-token rate-limit migration, fixed-window service,
  middleware integration with response headers, and unit tests.
- **Loop 553 shipped:** per-token API rate limiting (migration, fixed window,
  middleware, 429 + `Retry-After`/`X-RateLimit-*`, tests).
- **Loop 545 shipped:** SCIM 2.0 response schemas (list/user/group/service
  config), registry prune, resource preview/grants, and the three alert senders;
  every non-JSON endpoint (CSV, text, NDJSON, SQL, octet-stream) now documents
  its content type. A broad decode test covers the new models, and the live
  smoke reads variables/secrets/releases/maintenance/members/audit.
- **Loop 544 shipped:** typed organization, audit, member/invitation, import
  preview/apply, connection/picker, deployment compare/search/duration,
  prune, and platform maintenance responses.
- **Loop 543 shipped:** typed database, backup, cache, queue, bucket, domain,
  and preview responses, including the stats/history/key/parameter surfaces.
- **Loop 542 shipped:** the final gate for the first pass: control-plane clippy and
  235 lib tests pass, the release binary was rebuilt (3 m 51 s) and `make dev`
  restarted, the canary start shape was verified live on staging (then
  aborted), the SDK regenerates cleanly, and `make doctor` is green. The
  `/tmp/stratus-token` file was missing after the restart; it was recreated as
  `resume542` in `api_tokens` (same recovery recipe as below).
- **Loop 520 shipped:** the installer gained `--check`, a required dashboard
  password, preflight, and image overrides; verified check mode and the
  password refusal.
- **Loop 519 shipped:** first-install runbook; fixed invalid gateway YAML when
  TLS is enabled (nested volumeMount) and made `secrets.dashboardPassword`
  required so an install cannot silently disable the login gate.
- **Loop 518 shipped:** `make preflight` checks kubectl/helm, cluster/API, nodes,
  storage/ingress classes, CNPG, cert-manager, and RBAC before an install;
  verified on the dev cluster (2 expected warnings).
- **Loop 517 shipped:** typed environment status/metrics/health/commands/app
  members (32 models / 43 typed methods) and a `make dev` working-directory fix.
- **Loop 541 shipped:** typed `setApplicationMember`, `runLogDrain`,
  `sampleEnvironmentHealth`, and `testRouteAlert` responses; the generated Rust
  client is **232 models / 271 typed methods** across every JSON response
  (loops 543-545), plus `checkpointAuditLogs` and `verifyAuditLogs`.
- **Loop 540 shipped:** typed environment doctor and cache-purge responses.
- **Loop 539 shipped:** typed deploy-hook state, notification deliveries, test
  delivery, and retry responses; the earlier "Delivered channels" shape is
  shared.
- **Loop 538 shipped:** typed one-off command queue, pod list, Kubernetes event
  list, scheduler run, and environment restart responses; verified a live
  `true` command Job and cleanup (0 Jobs).
- **Loop 537 shipped:** typed maintenance status/enable and canary status/start/
  promote responses; canary start now returns the same snake_case status shape
  as the read endpoint; verified enable/disable live.
- **Loop 536 shipped:** typed pause/resume/lock/unlock and pending-discard
  responses; verified lock→unlock and discard live.
- **Loop 535 shipped:** typed route alert states/history/clears, alert send/
  sample, and certificate issue/remove responses; the TLS summary model is
  shared as `CertificateSummary`.
- **Loop 534 shipped:** typed route list and wake-history responses, including
  the nested TLS summary, verified against the live route table.
- **Loop 533 shipped:** typed scheduled-run list, single-task run, and retention
  preview responses; live smoke printed 26 tracked tasks and the dry-run counts.
- **Loop 532 shipped:** corrected the bootstrap test counts (370 → 371 after
  the client tests) and the Rust client counts to the generated values, removed
  the stale `cp-helmloop` Service/Secret, and recorded the resume results.
- **Loop 531 shipped:** final gate — `make ci`, clippy fixes for login throttling,
  release rebuild/restart, and handoff.
- **Loop 530 shipped:** gap inventory refresh for all shipped work.
- **Loop 529 shipped:** typed organization overview (43 models / 46 methods).
- **Loop 528 shipped:** typed application overview.
- **Loop 527 shipped:** per-IP dashboard login throttling (10 failures/15 min →
  429; success clears); verified with CSRF sessions.
- **Loop 526 shipped:** typed `getOrganization`.
- **Loop 525 shipped:** ADR-0008 image/chart distribution.
- **Loop 524 shipped:** `make doctor` reports the `make dev` process state.
- **Loop 523 shipped:** search respects application grants (restricted members
  no longer discover apps/environments/resources); verified empty for
  restricted and populated for admin.
- **Loop 522 shipped:** organization create/update return typed `Organization`
  models (45 typed methods).
- **Loop 521 shipped:** the final gate with the required dashboard password
  (`make ci` + chart render), docs refresh, and handoff.
- **Loop 516 shipped:** `make dev` now starts the local stack (env file,
  port-forwards, migrations, operator, control plane) and `make dev-stop` stops
  it; verified start/stop/restart plus Siren URLs.
- **Loop 515 shipped:** the member directory requires membership (it leaked
  names/emails/roles to any token) and the route CSV requires platform admin;
  verified 403/200 across non-member, viewer, and admin tokens.
- **Loop 514 shipped:** `make chart-sign` signs the published chart with a local
  cosign key and verifies it (tlog disabled); verified against Zot. Keys live in
  `dist/` and CI keyless signing remains an operator decision.
- **Loop 513 shipped:** `make doctor` runs the resume checklist (tools, cluster,
  pods, Jobs, port-forwards, health, Siren URLs, disk, binaries, git state) and
  exits non-zero on failures. Verified green against the live environment.
- **Loop 512 shipped:** typed pending changes, domains, and failed jobs —
  **23 models / 38 typed methods**; SDK tests and live smoke updated.
- **Loop 511 shipped:** global route/wake/traffic/alert reads require platform
  admin; verified 403 for a viewer and 200 for admin on all six endpoints.
- **Loop 510 shipped:** `make chart-publish` packages the chart, pushes it to an
  OCI registry, and reads the tag back. Verified against local Zot
  (`stratus/stratus:0.1.0`) including `helm template` from OCI; the tag was
  deleted. Public ghcr publishing still needs credentials/decision. CI packages
  the chart and checks the script.
- **Loop 509 shipped:** typed SDK coverage extended to organizations, users,
  members, and invitations — **19 models / 35 typed methods** — with nested
  `$ref` resolution and a live smoke run.
- **Loop 508 shipped:** sixteen global maintenance/trigger endpoints (alerts,
  samples, autoscale, prunes, certificate issue/remove, metrics, scheduled-run
  reads) now require platform admin; verified 403 with a viewer token and 200
  for the admin reads.
- **Loop 507 shipped:** usage/cost endpoints enforce `billing:read` (custom
  roles, finance, manager/developer/member defaults; viewers/restricted lose
  it). Verified 200→403→200 across a custom role, viewer, and developer.
- **Loop 506 shipped:** the Rust SDK generator emits typed models for every
  operation with a JSON response schema: 15 models, 31 typed methods (roles and
  tokens included), with tests and a live smoke run. The rest keep
  `serde_json::Value` until their schemas are written.
- **Loop 505 shipped:** audit log listing/export now require `audit:read` (via
  `require_permission_anywhere`); pruning is platform-admin only. Verified with
  an audit-only role: 200 read/export, 403 prune, 403 after clearing the set.
- **Loop 504 shipped:** `scripts/sbom.py` generates one CycloneDX 1.5 SBOM from
  every `Cargo.lock` (711 components from 10 lockfiles), `make sbom` validates
  it, and CI plus the image workflow upload the artifact. Cosign signing and
  registry attestations remain blocked on a signing identity/published registry.
- **Loop 503 shipped:** permission sets are exposed through the OpenAPI (create
  + `PATCH`), the generated Rust client (**337 methods**), the CLI
  (`--permission`, `role-update`), MCP (`update_role`, permissions on
  `create_role`, **274 tools**), and the dashboard role form/table.
- **Loop 502 shipped:** custom roles carry explicit permission sets (12-name
  catalog). All organization-level admin checks were reclassified (integrations,
  members, roles, settings, secrets, quotas, tokens), app access is derived from
  the set, and scoped token creation requires `tokens:manage`/manage access.
  Verified live with a deploy-only role: 403 on admin surfaces, 200 after
  granting the matching permission, 403 again after removing it.
- **Loop 501 shipped:** Vault Transit key unwrapping. `vault:v1:` material in
  the key file or `STRATUS_SECRET_KEY` is decrypted once at startup
  (`STRATUS_KMS_URL`, `STRATUS_KMS_TOKEN`, `STRATUS_KMS_TRANSIT_KEY`); a failed
  unwrap aborts boot. Verified with a local Transit stub: one decrypt call,
  sealed GitHub token written, then opened and sent to the GitHub stub. Chart
  values `secrets.kms.*` wire it. Both binaries pin the `ring` rustls provider.
- **Loop 500 shipped:** first real `helm install` and `helm upgrade` of the
  chart in a throwaway namespace, with locally built images and an external
  scratch database: 71 migrations on install, pod Ready, Service reachable;
  upgrade rolled a new pod with config/secret checksums and logged "no pending
  migrations". Added `operator.enabled` for shared clusters. Verified cleanup.
- **Loop 499 shipped:** chart resource names are release-scoped (`<release>-*`
  for non-`stratus` releases), so a second release no longer collides on
  cluster-scoped RBAC. The default render is unchanged apart from no longer
  creating the Namespace by default (`--create-namespace`).
- **Loop 498 shipped:** the chart runs migrations in a `migrate` init container,
  sets `SERVER_HOST=0.0.0.0` (the framework default broke probes and Services),
  and its README documents upgrades. Verified by building the Linux image and
  running it against a scratch database: 71 migrations from empty, then "no
  pending migrations" on the next rollout; pod Ready and Service reachable.
- **Tests 413** (domain 37, control plane 272, generated Rust client 5, shared
  secrets 10, operator 30, gateway 47, CLI 4, MCP 4, wake proxy 4), **281 MCP
  tools**; Rust client **233 models / 344 methods**. Loop 612 added no
  tests (routing is exercised live); control plane still 272.
- **Live:** staging 200, production 200 (scales to zero when idle),
  `ws.siren.local` OK; 6 pods at rest (production asleep after checks), 0 Jobs,
  only the `siren` application and PR 7 preview, the operator `smoke` fixture,
  no caches/databases/queues, no custom roles or org-scoped tokens left over.
  `make doctor` passes; the stack runs under `make dev` (PIDs in `.dev/`).
  Verified again after loop 597: health 200, staging/production/HTTPS 200, API
  401/200, 0 Jobs, no managed resources.
- **Disk:** **~8.4 GB host** after the loop-608 cleanup. The dev Zot
  registry container's data now lives on the external SSD
  (`/Volumes/PortableSSD/stratus-zot/registry`, mounted as `/var/lib/registry`),
  which freed ~4.4 GB in the OrbStack VM; `siren-pgvector` and an unused
  Calico image were removed. **Zot depends on the SSD being mounted** — if it
  is missing, the registry starts empty; re-push
  `127.0.0.1:5050/stratus/rust:1.100-bookworm` from the host image to restore
  the build base. A cold release build needs ~4.5 GB: build one binary, copy
  it out, and delete the target before the next build. Build in the Docker VM (not the external SSD,
  which is very slow for Cargo) and copy only the finished binary out.
- **Build note:** internal disk remains the default for builds. If it gets
  tight, `/Volumes/PortableSSD/tmp` is an optional fallback:
  `STRATUS_TARGET_DIR=/Volumes/PortableSSD/tmp/stratus-target` (or
  `STRATUS_CI_TARGET=.../stratus-ci-target` for `make ci`). It is exFAT and
  slower, with heavy small-file inflation — an SDK-only target measured
  **5.7 GB** — so use it only when required. Docker/OrbStack images and the
  kind node stay internal; do not move the VM to exFAT.
- **Build note:** the gateway image is rebuilt from the Zot rust builder because
  Docker Hub rate limits appear intermittently (`docker build -f
  /tmp/gwlinux.Dockerfile` with `FROM
  127.0.0.1:5050/stratus/rust:1.100-bookworm`, then `FROM gateway:linux`).
  Long builds go through `scripts/build-watchdog.py`. The watchdog writes to
  `<temp>/opencode/stratus-target` (or `STRATUS_TARGET_DIR`), not the
  `CARGO_TARGET_DIR` you exported.
- **Operator key:** the operator needs the same sealing key as the control
  plane. After loop 418 the dev key was rotated; `/tmp/start-cp.sh` holds the
  current value. The key can also be read from a file: set
  `STRATUS_SECRET_KEY_FILE` (the file wins over the env value) and
  `STRATUS_SECRET_KEY_PREVIOUS_FILE`; the chart mounts `secrets.keyFile.*`.
  Locally `/tmp/start-cp-keyfile.sh` + `/tmp/stratus-key` run the current pass
  from a file with the same key material. `STRATUS_SECRET_KEY_PREVIOUS` is not
  set (the rotation finished).
- **Known flake:** one staging deploy command failed with
  `127.0.0.1:5434` while a command Job printed `stratus-postgres:5432`; it did
  not reproduce. Retry/diagnose before changing code.

**What v0.1 has today:** repository builds pinned to a requested or resolved commit in a per-deployment Job, encrypted release snapshots, retained environment logs with a dashboard archive panel, scoped views, staged configuration (variables, resources, commands, probes, sizing), immutable releases with config snapshots, config-aware rollback, and config diffs, masked variable values, staged secrets that never touch the database, log drains, secret promotion out of the spec, organization-wide secrets, masked release snapshots, a `/docs` API reference, `.stratus` CLI defaults, preview PR comments, an environment doctor, Slack notifications, rate-limited public deploy hooks, gateway cache purge by host/tag/URL, complete managed Reverb (provisioning, cleanup, unique hosts, Pusher variables, allowed origins, export/import, preview parity), full dashboard CRUD, idle database/cache
sleep, persistent caches, automated certificates (local CA or cert-manager),
access grants, usage metering/quotas/CSV/alerts, zero-downtime rollouts with
automatic rollback, scheduled backup drills, deploy commands, external S3
buckets, PgBouncer pooling, searchable logs, an events timeline, awake windows,
dashboard users/tokens/settings, audit date filters, linked-resource editing,
MCP usage/current/organization/bucket/events/log resources, filtered audit CSV
download, an authenticated health probe, database read replicas, environment
instance sizing, a deployment concurrency guard with abandoned-deployment
recovery, email invitations, one-off environment commands, an S3 bucket object
browser, backup uploads to buckets, canary deployments, bucket downloads, live
log streaming, gateway maintenance mode, post-deploy commands, environment
pause/resume, database users, a deploy lock, safe environment clones, binary
bucket uploads, paginated bucket listings, gateway Prometheus metrics,
weighted canary traffic, cache stats/flush, database live stats,
per-application build config, deployment approvals, database/cache restarts,
invitation resend, invitation, deployment, usage-alert, approver, and digest
emails, organization audit webhook subscriptions with per-action filters,
HMAC-signed payloads, retries, and first-delivery cursors, presigned uploads
bound to a specific Content-Type, search results with highlighted matches,
route alert clears in the delivery history, a dry-run retention preview
before pruning, a downloadable import preview report, histogram labels in the
deployment-duration CSV, self-service password reset by email, audit webhook
delivery history, database user credential rotation, and optional email two-step
verification, HMAC-signed notification webhooks with signature-preserving
retries, cache memory auto-upsize, certificate expiry alerts, environment health
alerts (with recovery notifications), daily scheduled replica scaling,
idempotent application/deploy/managed-resource creation, 30-day
idempotency-key retention, per-organization audit retention, system-actor
attribution, resource/application/environment/organization audit timelines,
audit webhook actor filters, manual redelivery and delivery history, token
expiry/staleness alerts, automatic/lifecycle/email/stalled domain verification,
deployment approval reminders, and a broad CSV export surface (activity, health,
events, routes, certificates, members, tokens, deployments, backups, buckets,
users, invitations, runs, deliveries, slow queries, cache keys) documented in
OpenAPI.

### Pass checkpoint (loop 415)

- **No in-flight work.** Everything is pushed and the tree is clean; `git
  log --oneline -1` is authoritative.
- **Tests 319/319** (domain 37, control plane 194, shared secrets 5, operator
  26, gateway 46, CLI 4, MCP 4, wake proxy 4), MCP **238 tools**, **disk
  ~12 GB host / 4 GB Docker VM free** after removing the `stratus-target`
  directory,
  **6 pods** at rest (production wakes on request), **0 Jobs**, **deployments 183-188, 192-194, and 203-213
  succeeded**; deployments **182** and **191** failed their builds (BuildKit
  stopped), 205 was the deliberate bad-repository check, and 199-202 were the
  earlier git-context probe (removed). The throwaway `gitbuild`, `snapcheck`,
  `commitcheck`, and `pincheck` apps, their pods, and the registry tags were
  removed; test log chunks were deleted.
- **Loop 395 shipped:** private registry pull credentials (and automatic ECR token refresh). `PUT/DELETE
  /api/environments/{env}/registry` writes a dockerconfigjson Secret and
  patches `spec.imagePullSecrets`; operator applies it to the Deployment,
  canary, scheduler, and queue pods, the control plane to deploy/post-deploy
  and one-off command Jobs; dashboard section, CLI `registry-set`/
  `registry-clear`, MCP `set_environment_registry`/`clear_environment_registry`.
  Verified live with an authenticated throwaway registry: `ErrImagePull`
  without credentials, then 1/1 Running after `registry-set`; cleanup left the
  baseline pods.
- **Loop 396 shipped:** registry retention. `POST /api/registry/prune`,
  `stratus registry-prune`, MCP `prune_registry`, and a daily 04:55
  `maintenance:prune-registry` task delete tags that no environment or recent
  deployment references (keep defaults to `STRATUS_REGISTRY_RETENTION`, 10),
  through the OCI distribution API. Verified against the dev Zot: three tags,
  environment pinned to `t1`, dry run reported `t2, t3`, apply deleted them and
  left `t1`; audit recorded `registry.pruned`; cleanup removed the test repo.
- **Loop 397 shipped:** staged domain changes. Adding/removing a custom domain
  writes `pending.hosts` instead of patching `spec.hosts`; the next deployment
  applies the host list and clears it. The dashboard counts "domains" among
  staged changes and pending props now expose every section (not just `env`).
  Verified live with deployments 196-197: CR hosts unchanged at add time, then
  applied and cleared, then removal applied.
- **Loop 398 shipped:** external databases. `database-create --external --url`
  (API/UI/MCP too) stores the connection URL in `<name>-env` and creates a
  `Database` CR the operator does not provision; environments inject it like a
  managed database. Verified with `postgres://…@stratus-postgres:5432/stratus`
  and a one-off command that printed `DATABASE_URL`; invalid schemes return
  422; deleting the resource removed the Secret.
- **Loop 399 shipped:** bundled object storage. `objectStorage.enabled` in the
  chart adds a SeaweedFS S3 server and sets `STRATUS_S3_ENDPOINT`; bucket
  attachment falls back to it when the form omits an endpoint. Verified with a
  live SeaweedFS: fallback endpoint stored, upload/list/download round-trip,
  full cleanup. MinIO images are no longer anonymously pullable, hence
  SeaweedFS.
- **Loop 400 shipped:** preview comments edit in place. `previews.github_comment_id`
  stores the comment; pushes PATCH it, and closing edits it before deletion.
  Verified against a local GitHub sink: POST on open, PATCH on synchronize, PATCH
  removal on close.
- **Loop 401 shipped:** the app's `schedule:list`. A dashboard button and
  `POST /environments/{env}/schedule` run the runtime binary as a one-off
  command and link its log; Siren staging printed its real `inspire` hourly
  task. Scheduler wake verified: a `scheduler: true` environment's CronJob ran
  and completed while the web Deployment was asleep.
- **Loop 402 shipped:** OTLP tracing. The control plane builds with Laravel
  Rust's `opentelemetry` feature; `observability.otlpEndpoint` in the chart (or
  `OTEL_*` env) exports request spans. Verified against a local collector
  (`service.name=stratus`, route/status attributes).
- **Loop 403 shipped:** staged deploy and post-deploy commands now apply to the
  release that stages them (`staged_or_applied`), instead of one release late.
  Verified while probing git builds: deployment 202 ran the staged `true` after
  200/201 failed the stale default command.
- **Loop 497 shipped:** SCIM `PUT /Users/{id}` replacement — updates name,
  email (unique), active state, and role group. Verified live.
- **Loop 496 shipped:** SCIM discovery — `/scim/v2/ResourceTypes` and
  `/scim/v2/Schemas` describe the User/Group schemas behind the bearer token.
- **Loop 495 shipped:** preview-resource toggle in the CLI
  (`resource-preview … --skip`) and MCP (`set_resource_preview`); 273 tools.
  Verified live against a cache.
- **Loop 494 shipped:** organization-scoped API tokens — `api_tokens` gained
  `organization_id`; the auth middleware propagates org scope and all org/app/
  env checks enforce it. Create form/CLI/MCP/OpenAPI. Verified live: a
  local-org token listed only `local`, got **403** on a second organization,
  and still reached local applications.
- **Loop 493 shipped:** per-resource preview policies — Database/Cache/Queue
  CRs carry `preview` (default true); preview creation computes the attachable
  resource list and the operator replaces the derived environment's resources.
  Generic API/UI toggle and a Resources page Preview column. Verified live:
  a preview attached the shared cache and skipped the excluded one.
- **Loop 492 shipped:** custom roles in the CLI (`roles`, `role-create`,
  `role-delete`) and MCP (`list_roles`, `create_role`, `delete_role`); 272 MCP
  tools. Verified live through both.
- **Loop 491 shipped:** named custom roles — `organization_roles` backed by a
  built-in base role; memberships/invitations store `custom:<slug>`,
  authorization resolves to the base role. Admin-only create/delete, role
  options in the organization page, API/OpenAPI. Verified live: custom
  developer wrote, custom viewer was denied, delete-in-use 409.
- **Loop 490 shipped:** SAML SP-initiated logout — SAML logins store the
  NameID/session index; `/auth/saml/logout` starts IdP SLO, and the response to
  `/auth/saml/slo` completes it and clears the dashboard session. The dashboard
  logout link routes through SAML when configured. Verified live.
- **Loop 489 shipped:** SAML IdP-initiated single logout — SP metadata
  publishes the SLO endpoint and optional signing cert; `/auth/saml/slo`
  validates the signed LogoutRequest, invalidates the dashboard session, and
  returns a signed LogoutResponse form/redirect. Verified live end-to-end.
- **Loop 488 shipped:** SAML replay protection — signed responses and
  assertions go through saml-rs' in-memory replay cache (10k entries); a
  repeated IdP-initiated response is rejected. Verified live twice with the
  same body (first 302 `/`, second 302 `/login?saml_error=provider`).
- **Loop 487 shipped:** SAML start falls back to an auto-submitting HTTP-POST
  form when the IdP publishes no Redirect SSO endpoint. Verified live with a
  POST-only mock IdP (`/auth/saml` → 200 form with `SAMLRequest`).
- **Loop 486 shipped:** SAML IdP-initiated login, opt-in via
  `STRATUS_SAML_ALLOW_IDP_INITIATED` / `saml.allowIdpInitiated`; signed
  unsolicited responses provision users and open a session. Verified live with a
  mock IdP (302 `/`, dashboard 200, member membership).
- **Loop 485 shipped:** SAML 2.0 SP login — `/auth/saml` redirect, SP metadata,
  signed-assertion ACS at `/auth/saml/acs`, IdP metadata inline/file/URL,
  user provisioning and group-to-role promotion, login link, chart `saml.*`.
  Uses `saml-rs` with the pure-Rust bergshamra verifier. Verified live with a
  mock IdP: signed login 302, user/manager membership, session 200; tampered
  response rejected.
- **Loop 484 shipped:** SCIM 2.0 Groups — six assignable role groups
  (viewer/finance/restricted/developer/member/manager; owner/admin excluded),
  list/get, POST to add members, PATCH add/remove; removing from a group
  demotes to the default role. Verified live against a SCIM user.
- **Loop 483 shipped:** SCIM 2.0 user provisioning at `/scim/v2` (bearer
  `STRATUS_SCIM_TOKEN`, org via `STRATUS_SCIM_ORGANIZATION`). Create/update,
  list/filter, get, patch (active/name/groups), delete, ServiceProviderConfig;
  SCIM users are passwordless and join with the requested role group or the
  default. Chart `scim.*`, OpenAPI, CSRF exemption, audit. Verified live with
  `application/scim+json`.
- **Loop 482 shipped:** finance (read-only with usage visibility) and
  restricted (no application access except explicit app/environment grants)
  roles; the built-in role set now matches Laravel Cloud minus custom roles.
  Verified with a token-bound user: finance read/usage 200 and writes 403;
  restricted app access 403, and an explicit staging environment grant allowed
  maintenance on/off.
- **Loop 481 shipped:** organization roles expanded to
  owner/admin/manager/developer/member/viewer. Viewer is read-only (blocked at
  every application/environment/resource write); manager/developer write like
  the legacy member; org admin endpoints stay owner/admin. Dashboard role
  pickers, invitation validation, and OpenAPI updated.
- **Loop 480 shipped:** the sealing key can come from a mounted file
  (`STRATUS_SECRET_KEY_FILE` / `STRATUS_SECRET_KEY_PREVIOUS_FILE`), with Helm
  `secrets.keyFile.*` mounting a KMS/CSI or external-secrets Secret. Verified
  live with env key removed: health OK, sealed CR env values opened.
- **Loop 479 shipped:** external cache attachments (Redis/ElastiCache) —
  `external` + `url` on cache create, operator status without workloads, a
  `<name>-env` Secret, 422 for managed-only operations, CLI/MCP/OpenAPI and the
  dashboard. Verified live with API, CLI, and MCP; also fixed the operator's
  missing `blocked_paths` initializers.
- **Loop 478 shipped:** final live/CI state confirmed; pass ends here.
- **Loop 477 shipped:** final candidate/CI-backlog note.
- **Loop 476 shipped:** final pass-stats reconciliation.
- **Loop 475 shipped:** audit page User agent field.
- **Loop 474 shipped:** pass handoff/cleanup at the 750k stop line; target
  removed, live/CI state recorded.
- **Loop 473 shipped:** CLI `audit --user-agent` now sends the filter; verified
  two matching rows.
- **Loop 472 shipped:** audit user-agent filter (API/CSV/CLI/MCP); verified.
- **Loop 471 shipped:** pass handoff/cleanup: live checks, CI note, target
  removed, state/tests/tools/disk refreshed.
- **Loop 470 shipped:** inventory/SDK count (319 methods) and performance
  stats reconciliation; no code.
- **Loop 469 shipped:** audit timeline shows client IP; `docs/05` contract
  status note. Frontend build passes.
- **Loop 468 shipped:** `stratus tokens` LAST IP column and a `docs/02`
  implementation-status note.
- **Loop 467 shipped:** audit IP filter in the CLI (`--ip`) and MCP; verified.
- **Loop 466 shipped:** OpenAPI documents the audit `ip` filter; SDK
  regenerated.
- **Loop 465 shipped:** pass handoff: state/tests/tools counts, live/disk, and
  the reset checklist refreshed.
- **Loop 464 shipped:** `docs/03` implementation-status section (stack,
  identity, secrets, builds, integrations, remaining gaps); no code.
- **Loop 463 shipped:** API token last-used IP captured by the auth middleware
  and shown in the API/UI; verified with `203.0.113.50`.
- **Loop 462 shipped:** README/`docs/06` status refresh (tests, SSO, tokens,
  providers, cache, gateway rules); no code.
- **Loop 461 shipped:** audit IP filter (API/CSV/UI); verified with
  `198.51.100.9`.
- **Loop 460 shipped:** gateway request body limit (`maxBodyBytes`, 413);
  verified on staging with a rebuilt gateway image.
- **Loop 459 shipped:** audit CSV/timelines include client IP and user agent;
  verified the `application.created` row with `198.51.100.9`.
- **Loop 458 shipped:** gateway blocked path prefixes (`blockedPaths` CRD,
  API/UI/CLI/MCP); gateway rebuild verified 403/200 on staging. Loop 457
  shipped session revocation (`session_version` + "sign out everywhere").
- **Loop 456 shipped:** audit client IP/user agent (request context in API and
  dashboard middleware) and `application.created` auditing. Verified with
  `x-real-ip` (forwarded-for is stripped by the framework).
- **Loop 455 shipped:** application duplication (config + non-preview envs,
  paused; no resources/domains/previews) via API/CLI/MCP. Verified siren→copy.
- **Loop 454 shipped:** multi-arch image workflow (buildx + QEMU, amd64/arm64,
  OCI export, no push). Verification is CI-only; publishing remains deferred.
- **Loop 453 shipped:** environment-scoped API tokens (application derived);
  verified staging 200 / production+preview 403.
- **Loop 452 shipped:** token create/delete in the CLI and create/delete/rotate
  in MCP (268 tools); scoped create verified live.
- **Loop 451 shipped:** Bitbucket pull-request webhooks (create/update/delete
  previews, URL-token auth). Verified live with PR 998.
- **Loop 450 shipped:** application-scoped API tokens — `application` on create,
  enforced across app/env/preview/deployment/resource checks and listings.
  Verified with a scoped vs unscoped token (200/403).
- **Loop 449 shipped:** OIDC group-to-role mapping — admin values promote
  provisioned users (never demote existing ones). Verified with two fake users
  (admin vs member).
- **Loop 448 shipped:** per-application remote BuildKit address (API/UI/CLI/MCP);
  remote builds take precedence over the in-cluster Job. Verified with a bogus
  address (0 Jobs, connection error).
- **Loop 447 shipped:** inventory/SDK count reconciliation (317 generated
  methods); no code.
- **Loop 446 shipped:** CI flake fix — the fake `buildctl` tests now use unique
  temp dirs and retry only `ETXTBSY`; pass closed with this handoff.
- **Loop 445 shipped:** users page marks SSO-provisioned accounts and 2FA state.
  Verified with a dashboard session.
- **Loop 444 shipped:** preview database status (name + branched/shared) and a
  conditional refresh action. Verified with PR 7.
- **Loop 443 shipped:** platform maintenance panel on the schedules page (sink
  and cache status + run/prune buttons). Verified with a dashboard session.
- **Loop 442 shipped:** platform maintenance API/CLI/MCP — status plus on-demand
  log-sink run/prune, build-cache prune, and secrets reseal (`dry_run`), platform
  admin only. MCP now 265 tools. Verified live.
- **Loop 441 shipped:** pass measurements in `docs/09` (24 loops in ~2.4 h,
  ~6 min/loop, ~203k context/hour, 565 tool calls, no stalls).
- **Loop 440 shipped:** composite GitHub Action
  (`.github/actions/stratus-deploy`) that triggers a deploy with optional image
  and commit and exports the deployment id/status. Verified against a throwaway
  environment.
- **Loop 439 shipped:** GitLab/Bitbucket OpenAPI coverage; generated Rust client
  now has 312 methods and regenerates cleanly in tests.
- **Loop 438 shipped:** Bitbucket OAuth consumer install — organization button,
  state, Basic-auth code exchange, `/user` validation, sealed storage. Verified
  against a local stub.
- **Loop 437 shipped:** GitLab OAuth App install — organization button, state +
  authorize, callback exchange, `/user` validation, sealed storage. Verified
  against a local OAuth stub.
- **Loop 436 shipped:** GitLab/Bitbucket CLI and MCP commands (ten operations;
  MCP now 260 tools). Verified against the disconnected live API.
- **Loop 435 shipped:** Bitbucket provider — sealed token, repository/branch
  discovery, organization section, application picker, clone-token fallback.
  Verified against a Bitbucket stub.
- **Loop 434 shipped:** GitLab provider — sealed token connect, project and
  branch discovery, organization section, application project picker, and
  clone-token fallback. Verified against a GitLab stub.
- **Loop 433 shipped:** build cache quota — `maintenance:prune-build-cache`
  measures `/cache/buildkit` on the shared PVC and clears it over the limit
  (`STRATUS_BUILD_CACHE_MAX_MB`, daily 04:10). Verified with a seeded PVC.
- **Loop 432 shipped:** feature-gap inventory refresh — stale rows (secrets,
  log retention, error tracking, SDKs, GitHub, importers, SSO) marked done with
  loop references, release remainders and the suggested order rewritten.
- **Loop 431 shipped:** log sink retention — `logs:sink-prune` deletes sink
  objects older than `STRATUS_LOG_SINK_RETENTION_DAYS` (30), daily 03:58.
  Verified with a list/delete stub (only the old object deleted).
- **Loop 430 shipped:** generated Rust SDK — `packages/api-client/generate-rust.py`
  emits 302 async methods from the OpenAPI document into a standalone crate;
  generated request/bearer test plus a live `smoke` example against staging.
  CI checks fmt/test/regeneration.
- **Loop 429 shipped:** GitHub OAuth App install — organization button,
  `/auth/github` state + authorize, callback token exchange and `/user`
  validation, sealed storage; manual token stays as fallback. Verified against
  a local OAuth stub.
- **Loop 428 shipped:** OIDC single sign-on — discovery, state + PKCE, code
  exchange, userinfo identity, user/membership provisioning, login-page link,
  audit. Verified against a local provider (login, provisioning, bad state 400).
  SAML and custom roles remain.
- **Loop 427 shipped:** Laravel Cloud import — preview applications with
  repository/framework/env count and import one with all environments, branches,
  and variables (sealed, paused). JSON:API parsing, API/CLI/MCP; verified
  against a stub. All three importers (Forge, Heroku, Laravel Cloud) are done.
- **Loop 426 shipped:** shared BuildKit cache — chart `build.cache` creates a
  `stratus-build-cache` PVC, build Jobs mount it at `/cache` and use
  `--root /cache/buildkit`. Verified: first build populated 1.5 GB, second
  build printed `#6 CACHED` and compiled in 0.08 s. CI now renders the chart.
- **Loop 425 shipped:** Heroku app import — preview apps with config var counts
  and import one (by id/name) as an app plus a paused production environment;
  config vars sealed, no repository (Heroku does not expose it), token not
  stored. API/CLI/MCP; verified against a stub.
- **Loop 424 shipped:** Laravel Forge site import — preview a server's sites
  and import one as an app plus a paused `<slug>-production` environment; the
  `.env` is parsed and sealed, the token is never stored, and the existing
  manifest import handles rollback. API/CLI/MCP; verified against a stub.
- **Loop 423 shipped:** framework detection from the repository root
  (`Cargo.toml` → laravel-rust, plus php/go/ruby/python/node); the application
  picker stores the detected framework, and API/CLI/MCP expose it.
- **Loop 422 shipped:** GitHub connection in CLI/MCP — `github-status`,
  `github-connect`, `github-disconnect`, `github-repos`, `github-branches`, and
  the five MCP tools (243 total). Verified against the GitHub stub.
- **Loop 421 shipped:** GitHub connect. Organizations store a sealed token
  (`github_token`/`github_login`); API status/connect/disconnect, repository and
  branch discovery; dashboard connect form and an application repository
  picker; in-cluster build Jobs use the organization token for the clone.
  Verified against a local API stub including the build Job's authenticated
  clone attempt; disconnected and removed the test app afterwards.
- **Loop 420 shipped:** long-term log sink. `logs:sink` copies the last 26 h of
  retained chunks to an S3 bucket (`STRATUS_LOG_SINK_BUCKET`, prefix default
  `logs/`) as deterministic per-chunk NDJSON objects; scheduled hourly at :50
  and disabled when no bucket is configured. Verified against a local
  path-style recorder: one object, then the same key overwritten on a second
  run; cleanup removed the bucket, Secret, and files.
- **Loop 419 shipped:** per-application `preview_database_branch` (migration
  2027_01_28). True branches the base database for each new preview unless the
  request overrides it; the webhook path uses the setting with the env flag as
  fallback. Dashboard "Preview databases" select, API/CLI/MCP included.
  Verified: PR 999 got `siren_pr_999` and a 1/1 pod; PR 998 shared `siren` and
  ran no branch Job; deleting both dropped the branch. The pass also fixed the
  operator serializing `None` preview spec fields as `null`, which the CRD
  rejected (new previews could not reconcile).
- **Loop 418 shipped:** `maintenance:reseal-secrets [--dry-run]` re-seals
  `pending.env` in Postgres, CR `env` values (all CRs, including Reverb and
  previews), and deployment snapshots. Plaintext sensitive values are sealed,
  previous-key values move forward, current-key values are untouched
  (idempotent), and unopenable values are reported. Verified live: sealed 12
  plaintext CR values, captured snapshot 218, rotated the dev key with the old
  one in `STRATUS_SECRET_KEY_PREVIOUS`, resealed 12 + 1, dropped the previous
  key, and confirmed reads, staging/production 200, and `ws` OK. No pod
  rollout was needed because the decrypted plaintext did not change.
- **Loop 417 shipped:** staged `env` values in `environments.settings` are
  sealed in Postgres (`enc:v1:` for sensitive keys); `open_pending`/`open_env`
  feed the variables API, `effective_env`, the dashboard props, and
  `GET …/pending` (now masked). Verified end-to-end with a throwaway
  environment: DB ciphertext, API mask/reveal, CR ciphertext, pod plaintext,
  pending cleared, full cleanup. CI gained `cargo fmt --check` for the control
  plane, operator, CLI, MCP, and gateway.
- **Loop 416 shipped:** the dashboard deploy form has an optional commit input;
  it posts to the existing validated deploy route. Frontend types/build pass.
- **Loop 415 shipped:** retained-log NDJSON export. The API streams chunks with
  `application/x-ndjson` and an attachment filename; the dashboard has a
  download link; CLI (`logs-archive-export`) and MCP (`export_log_archives`)
  expose it. Verified on staging.
- **Loop 414 shipped:** sealed environment variables in the `Environment` CR.
  Sensitive values are AES-256-GCM (`enc:v1:`) on create and staged rollout,
  opened by the operator before building workloads and by the control plane's
  variables/deploy/command reads. The chart generates/preserves
  `STRATUS_SECRET_KEY` for both services. Verified with a throwaway git app;
  DB settings remain plaintext.
- **Loop 413 shipped:** retained-log search. `GET …/logs/archive/search?q=`
  does a case-insensitive `ILIKE` with escaped wildcards, returns matching
  chunks with a first-line snippet and match count; the logs page has a search
  form, and CLI/MCP expose it. Verified on staging (`Server` hit, `zzzz`
  empty). The release build used `scripts/build-watchdog.py` (3 m 13 s, no
  hang).
- **Loop 412 shipped:** the environment logs page lists retained chunks with a
  plain-text view, retention window, and a CSRF-protected "Capture now" form.
  Verified with a dashboard session on staging; `npm run types:check` and
  `npm run build` pass.
- **Loop 411 shipped:** commit-pinned deploy hooks. The deploy API, public
  hook, CLI (`deploy --commit`) and MCP accept a 7-40 hex SHA; git builds check
  it out, and invalid values return 422. Verified: hook deployment 212 built an
  older commit (version one) while HEAD was version two; a normal deploy 213
  built HEAD (version two).
- **Loop 410 shipped:** commit-pinned git builds. The Job prints
  `stratus-commit: <sha>` after `git rev-parse HEAD`; the backend reads it from
  the logs and `set_build` stores it, so `commit_sha` is the real revision
  (deployment 211: `ad74f58…`). The build step uses
  `git -c safe.directory=/src` because the emptyDir is root-owned.
- **Loop 409 shipped:** retained environment logs. An hourly task copies each
  environment's container logs into incremental `log_archives` chunks (capped
  at 512 KB, newest bytes kept); a daily task prunes beyond
  `STRATUS_LOG_RETENTION_DAYS` (default 7, `0` disables). API (capture/list/
  show/prune), CLI (`logs-archive*`), MCP (4 tools), and console commands.
  Verified on staging: incremental capture skipped unchanged pods, show
  returned the content, and a 30-day-old chunk was pruned; details in
  `docs/07`.
- **Loop 408 shipped:** deployment snapshots are encrypted at rest
  (`services/snapshots.rs`, AES-256-GCM via `STRATUS_SECRET_KEY` or `APP_KEY`,
  `enc:v1:` prefix, legacy plaintext pass-through, previous-key fallback).
  Verified: deployments 207/208 stored ciphertext, the API/compare masked the
  decrypted values, and rollback read the sealed snapshot (deployment 209).
- **Loop 407 shipped:** git-source builds in a Kubernetes Job. With
  `STRATUS_BUILD_IN_CLUSTER=true|auto` (chart `build.inCluster`), the control
  plane creates a Job that clones the environment branch, mounts the generated
  Dockerfile from a ConfigMap, runs an ephemeral rootless BuildKit daemon
  (`buildctl-daemonless.sh`), pushes, and prints its metadata; the control plane
  records the digest from the logs and deletes the Job, ConfigMaps, and git
  Secret. `auto` only picks a Job for cloneable repositories, so Siren keeps its
  local-source path. Verified deployments 203/204/206 and a bad-repository
  failure (205) against a git-served tiny app; details in `docs/07`.
- **Loop 404 shipped:** command Jobs are deleted with their environment (and in
  the application cascade), using foreground propagation so completed pods do
  not outlive the environment. Verified: env delete left 0 Jobs and 0 command
  pods (previously orphaned pods survived).
- **Loop 405 shipped:** Sentry error tracking. `SENTRY_DSN` (chart
  `observability.sentryDsn`) initialises the client and adds the tracing layer;
  `diagnostics:error` flushes one tracing event and one message. Verified with
  a local envelope sink (2 envelopes).
- **Loop 406 shipped:** `CONTRIBUTING.md`, `SECURITY.md`, and
  `CODE_OF_CONDUCT.md`, linked from the README.
- **The post-compaction pass shipped loops 417-497; the 395-416 pass shipped 22 loops.** Private-registry pulls, registry
  retention, staged domains, external databases, bundled SeaweedFS, preview
  comment editing, `schedule:list` + scheduler proof, OTLP tracing, staged
  deploy commands, command-Job cleanup, Sentry error tracking, community files,
  git-source builds in an in-cluster Job, encrypted deployment snapshots,
  retained environment logs, commit-pinned git builds, commit-pinned deploy
  hooks, the dashboard archive panel, archive search, NDJSON log export, sealed
  CR variables, the dashboard commit field, and (in the next pass) sealed
  `pending` settings in Postgres.
  The previous 44-loop run (351-394) ended with 282 tests; this pass took the
  total to **296**.
- **Queue/hook state:** staging deploy hook enabled (rotation/revocation
  tested); deploy-hook rate limit defaults to 10/minute.
- **`make yaml`** now ignores `node_modules` (the TypeScript client install
  otherwise broke the check locally).
- **Siren 0.2.0 is live:** staging and `staging-reverb` (1/1) run
  `host.docker.internal:5050/siren:manual-180` (laravel-rust 0.2.0; the Reverb
  crate source is identical to 0.1.4). Production and PR 7 still use the
  `siren:linux` tag, which was re-pointed to the same `manual-180` digest after
  the image-prune incident.
- **Deploy hook:** staging has an enabled hook
  (`GET /api/environments/staging/deploy-hook`); rotate/revoke from the
  dashboard, CLI (`stratus deploy-hook`), or MCP.
- **Published + CI green:** origin is `git@github.com:flakolefluk/stratus.git`.
  HEAD **`55cfcf1`** is green (`48441822800`). Pushes `48440341559` and
  `48441572493` failed because the new `crates/secrets` joined the offline
  domain workspace; `55cfcf1` excludes it and adds a dedicated
  `fmt/clippy/test` step. Earlier runs: `48438028582` (archive search),
  `48361614465` (commit pinning), `48359051952` (log retention).
- **Siren moved** to the `laravel-rust` repo root; `/tmp/siren-build-src` was
  re-synced and the docs paths updated.
- **Managed Reverb (loop 359):** `staging-reverb` is now created by the control
  plane (`stratus reverb staging --enable`), not by hand. The app and CR share
  a generated key/secret, and `ws.siren.local` returns `{"health":"OK"}`.
  Disable deletes the CR and removes the variables (host 404); re-enable mints
  a fresh secret and rolls both sides.
- **Live (last check):** prod (Host `127.0.0.1`) / staging / PR 7 / HTTPS
  **200**, `ws.siren.local` `/up` `{"health":"OK"}`, API **401/200**,
  `/api/health` **200**. Production and PR 7 are scaled to zero and wake on
  request; the first request after a wake can take a few seconds.
- **Staging and Reverb run `host.docker.internal:5050/siren:manual-180`**,
  built by the control plane through BuildKit (npm + cargo). Staging's deploy
  command is `/usr/local/bin/siren migrate --force`; the Reverb CR command is
  `/usr/local/bin/siren reverb:start` (3/3 replicas). The Deployment has **no**
  `SERVER_HOST`/`SERVER_PORT` env; the image's baked ENV makes it log
  `Server running at http://0.0.0.0:8080`. Zot is running on `:5050`;
  `stratus-buildkit` is stopped after the loop.
- **Gateway port-forwards** (18084/18443) were restarted after the gateway roll;
  restart them whenever they return `000`.
- **Loop 275 shipped:** organization audit webhook subscriptions with
  `deployment.*`-style action filters, HMAC-SHA256 signing, a cursor that
  starts at the newest event, retry on failure, a test send, on-demand
  dispatch, API/CLI/MCP/dashboard management, and a five-minute scheduled
  dispatcher.
- **Loop 276 shipped:** presigned PUT URLs can be bound to a normalized
  `Content-Type` (`X-Amz-SignedHeaders=content-type;host`), so a leaked upload
  URL only works for that type; API/dashboard/CLI/MCP accept the optional
  parameter and invalid types return **422**.
- **Loop 277 shipped:** global search results highlight every case-insensitive
  match in names, slugs, resource owners, buckets, and hostnames with a React
  `<mark>` component that never injects HTML; verified with a server-side
  render (including an escaped `<script>` probe) and the live `/search` page.
- **Loop 278 shipped:** the route alert history now includes dedupe-window
  clears (`route.alert_state_cleared` / `route.alert_states_cleared`) with the
  deleted count and kind, shown on the routes page as `cleared` / `cleared all`
  and in CLI `routes-alerts-history`; MCP `list_route_alerts` returns them too.
- **Loop 279 shipped:** `/schedules?preview_days=N` (and
  `GET /scheduled-runs/retention-preview?days=N`, CLI
  `schedules-retention-preview`, MCP `preview_retention`) dry-runs audit,
  deployment, preview, and metric-sample retention together and reports what
  each would delete; deployment counts split would-delete from kept latest
  successes. Nothing is deleted by the preview.
- **Loop 280 shipped:** the import preview page has a **Download plan (JSON)**
  button that POSTs the same manifest + options to
  `/applications/import/preview/download` and returns the dry-run plan as an
  `import-plan.json` attachment, without creating anything.
- **Loop 281 shipped:** the deployment-duration CSV has a `duration_bucket`
  column (`under_5s`, `under_30s`, `under_2m`, `under_10m`, `over_10m`) from
  the same boundary function as the summary histogram, with boundary tests.
- **Loop 282 shipped:** email password reset (`/forgot-password`, hashed
  60-minute tokens, neutral copy, `PasswordResetMail`, `user.password_reset`).
- **Loop 283 shipped:** audit webhook delivery history
  (`GET .../deliveries`, org page Recent deliveries, CLI/MCP).
- **Loop 284 shipped:** database user credential rotation
  (`POST .../rotate`, Secret rewrite, scrubbed old password) plus the
  underscore-role Secret-name fix.
- **Loop 285 shipped:** optional email two-step verification
  (`login_codes`, `/two-factor`, profile toggle, audited).
- **Loop 286 shipped:** HMAC-signed application notification webhooks
  (write-only secret; `X-Stratus-Signature`/`X-Stratus-Event`) plus the CLI
  fix that stopped `app-update` clearing unset notification fields.
- **Loop 287 shipped:** cache memory auto-upsize (three ≥90% samples → +50%,
  max 8 GB; task/API/CLI/MCP, dashboard note, audit).
- **Loop 288 shipped:** notification retries keep the original HMAC secret
  (stored per delivery, never serialized).
- **Loop 289 shipped:** certificate expiry alerts (daily 04:30, app
  webhook/email, 24h dedupe, audited).
- **Loop 290 shipped:** environment health alerts (five-minute task, three
  unready samples, signed webhook/email, 1h dedupe, audited).
- **Loop 291 shipped:** daily UTC scheduled replica scaling in the operator
  (`scheduledReplicas` + window fields, CRD/API/dashboard/CLI/MCP).
- **Loop 292 shipped:** idempotent deploys (`Idempotency-Key`, unique per
  environment, replay-safe race handling).
- **Loop 293 shipped:** queue alert dedupe-window visibility and per-queue/
  clear-all actions (API/CLI/MCP/queue page, audited).
- **Loop 294 shipped:** idempotent application creation (`Idempotency-Key`,
  unique per organization, CLI `ship --idempotency-key`).
- **Loop 295 shipped:** organization page pause/resume for audit webhooks
  (audited, cursor preserved).
- **Loop 296 shipped:** environment recovery alerts (`environment.healthy`,
  `environment.recovered`) once a previously alerted environment is ready.
- **Loop 297 shipped:** `Idempotency-Key` for managed-resource creation
  (`POST /applications/{app}/{databases,caches,queues,buckets}`). A retry
  replays the original body with `idempotent_replay: true`, skips quota
  checks, and never re-attaches a bucket; a key reused for a different
  resource kind returns 409. CLI `--idempotency-key` and MCP
  `idempotency_key` on all four create commands/tools.
- **Loop 298 shipped:** managed-resource audit now distinguishes creation from
  update (`database.created`/`.updated`/`.deleted`, same for cache and queue)
  instead of a single `*.upserted`, so audit filters and webhook subscriptions
  can target creation. The idempotency-key table prunes rows older than
  `STRATUS_IDEMPOTENCY_RETENTION_DAYS` (default 30) at 03:05, appears in the
  schedules page, can be run on demand, and is counted by the retention
  preview.
- **Loop 299 shipped:** every scheduled task runs under a `system:<task>` audit
  actor (e.g. `system:cache_auto_upsize`) and deploy jobs under
  `system:deploy`, so audit filters separate automation from people. The
  database, cache, and queue pages render the last 20 audit entries for that
  resource (when, actor, action, detail).
- **Loop 300 shipped:** database-user credentials are audited:
  `database.user_created` (with privileges), `database.user_rotated`, and
  `database.user_deleted`. Metadata carries only the user name, never the
  password or URL.
- **Loop 301 shipped:** the database, cache, and queue activity timeline can be
  downloaded as CSV (`GET /{resources}/{name}/activity.csv`, web and API), with
  RFC-style quoting and an attachment filename; the dashboard Activity header
  links to it.
- **Loop 302 shipped:** buckets join the activity timeline: the bucket page
  shows its last 20 audit entries (create/update/delete and object operations)
  with a CSV download at `GET /buckets/{bucket}/activity.csv`.
- **Loop 303 shipped:** the environment page shows its last 20 audit entries
  (deploys, updates, health, recovery, commands) with a CSV download at
  `GET /environments/{environment}/activity.csv` (web and API).
- **Loop 304 shipped:** `stratus resource-activity <kind> <name>` and MCP
  `export_resource_activity` expose the same CSV for databases, caches, queues,
  buckets, and environments; MCP now has **214 tools**.
- **Loop 305 shipped:** audit webhook subscriptions can re-send the newest
  matching event (or a specific `event_id`) without moving the cursor:
  `POST .../audit-subscriptions/{id}/redeliver`, a dashboard Redeliver button,
  CLI `audit-subscription-redeliver`, and MCP `redeliver_audit_subscription`
  (**215 tools**). Also fixed the delivery resolver to match capitalized
  resource subject types (`Database`), so `database.*`, `cache.*`, and
  `queue.*` subscriptions actually receive those events.
- **Loop 306 shipped:** application updates now record `application.updated`
  with the changed fields (secrets reduced to a boolean), and the application
  page shows its audit timeline with a CSV download. Fixed the environment
  health mail template, which was missing `{% endblock %}` since loop 296 and
  made every health-alert email fail; a live health alert now renders and logs
  the message.
- **Loop 307 shipped:** organizations can shorten their audit retention
  (`audit_retention_days`, 1 to the platform window) from the quotas form, the
  organization API, CLI `org-update --audit-retention-days`, and MCP
  `update_organization`. The daily audit prune resolves events to their owning
  organization and deletes them past that organization's cutoff. Fixed
  `org-update` to omit unset fields so it no longer clears quotas/notifications.
- **Loop 308 shipped:** audit webhook subscriptions accept actor filters
  (`actors`, default `*`, prefixes such as `system:*` or exact emails) in the
  dashboard, API, CLI (`--actors`), and MCP, so organizations can exclude
  automation or watch one actor. The filter is applied to dispatch and
  redelivery.
- **Loop 309 shipped:** the organization page shows the organization-wide
  audit stream (events resolved across its applications, environments,
  resources, buckets, deployments, and hosts) with subject labels and a CSV
  download at `GET /organizations/{organization}/activity.csv` (web and API).
- **Loop 310 shipped:** each audit webhook row on the organization page has an
  inline form to edit its URL, action filters, and actor filters (POST
  `.../audit-subscriptions/{id}/update`), using the existing PATCH validation.
- **Loop 311 shipped:** a daily 04:45 task emails the owner of any API token
  expiring within `STRATUS_TOKEN_EXPIRY_ALERT_DAYS` (default 7), audits
  `token.expiry_alert`, and dedupes per token for 24 hours. The task is listed
  on the schedules page and can be run on demand.
- **Loop 312 shipped:** `stratus org-activity <organization>` and MCP
  `export_organization_activity` expose the organization CSV stream; MCP now
  has **216 tools**.
- **Loop 313 shipped:** the tokens page shows days remaining for each expiring
  token, with an amber badge at 7 days or fewer, "expires today", and
  "expired"; the JSON API includes the same `days_remaining`.
- **Loop 314 shipped:** tokens unused for 30+ days (or never used since
  creation) get an amber "unused N day(s)" badge, backed by
  `days_since_used` and `stale` in the tokens API.
- **Loop 315 shipped:** each gateway host in the route table links to
  `?host=<host>`, which renders that host's last 20 audit events (certificate
  and alert changes) with a CSV download at
  `GET /routes/{host}/activity.csv` (web and API).
- **Loop 316 shipped:** a daily 08:30 task emails the application alert address
  when a deployment has waited for approval longer than
  `STRATUS_APPROVAL_REMINDER_HOURS` (default 12), audits
  `deployment.approval_reminder`, and dedupes per deployment for 24 hours.
- **Loop 317 shipped:** the environment deployments list shows an amber
  "waiting Nh" badge on queued deployments that still need approval.
- **Loop 318 shipped:** environment readiness and Kubernetes event lists export
  as CSV (`/environments/{environment}/health-history/export?hours=24` and
  `/environments/{environment}/events/export?limit=N`) from the web and API,
  with download links on the environment page and events page.
- **Loop 319 shipped:** the audit log page pages through history 200 events at
  a time with "Older events" and "Back to newest" links that preserve the
  action/actor/subject/day filters.
- **Loop 320 shipped:** audit `action` and `actor` filters accept a trailing `*`
  (`cache.*`, `system:*`) on the page, API, and CSV export, so automation and
  resource families can be isolated with one filter.
- **Loop 321 shipped:** database slow queries export as CSV
  (`/databases/{database}/slow-queries/export`).
- **Loop 322 shipped:** cache keys export as CSV
  (`/caches/{cache}/keys/export?pattern=*&limit=N`), with download links on the
  database and cache pages.
- **Loop 323 shipped:** every resource activity timeline links "Open in audit
  log" with a subject filter, next to the CSV download.
- **Loop 324 shipped:** a daily 05:30 task re-checks pending custom domains,
  marks the ones that now resolve as verified, and audits `domain.verified`
  under `system:domain_verification`.
- **Loop 325 shipped:** custom domains audit their lifecycle: `domain.created`,
  `domain.verified` (manual, `automatic: false`), and `domain.deleted`.
- **Loop 326 shipped:** the audit webhook resolver now maps `domain` subjects to
  their organization (via the domain's environment), and falls back to event
  metadata for `environment` when the row is gone, so `domain.deleted` still
  reaches org timelines and subscriptions.
- **Loop 327 shipped:** verifying a domain (manual or automatic) emails the
  application alert address once per transition, using `mail.domain-verified`;
  repeat manual verifications do not send again and record `notified: false`.
- **Loop 328 shipped:** a daily 05:45 task emails the application alert address
  when a pending domain has not resolved for
  `STRATUS_DOMAIN_PENDING_ALERT_DAYS` (default 7), audits
  `domain.verification_stalled`, and dedupes weekly per host.
- **Loop 329 shipped:** the environment domains list shows when each domain was
  last checked (`updated_at`).
- **Loop 330 shipped:** OpenAPI documents the twelve new CSV exports (resource,
  organization, and host activity; environment health/events; slow queries;
  cache keys) and the organization `audit_retention_days` field.
- **Loop 331 shipped:** the route table exports as CSV
  (`/routes/export?application=&state=&tls=`) with host, application,
  environment, state, replicas, TLS, traffic, and 5xx columns.
- **Loop 332 shipped:** the audit page, API, and CSV accept trailing `*` on
  `subject_type` and `subject_id` too (`siren*`, `env*`).
- **Loop 333 shipped:** `resource-activity host <host>` and the MCP
  `export_resource_activity` `host` enum fetch a gateway host's audit CSV.
- **Loop 334 shipped:** environment and organization member lists export as CSV
  (`.../members/export`) with download links on both pages.
- **Loop 335 shipped:** the token inventory exports as CSV
  (`/tokens/export`) with scopes, user, expiry, last use, idle days, and stale
  flag.
- **Loop 336 shipped:** one environment's deployment history exports as CSV
  (`/environments/{environment}/deployments/export`) with status, commit,
  image, approval, and duration.
- **Loop 337 shipped:** an application's attached buckets export as CSV
  (`/applications/{application}/buckets/export`) with endpoint, region, name,
  path style, and creation time.
- **Loop 338 shipped:** the route table's certificate inventory exports as CSV
  (`/certificates/export`) with issuer, expiry, days remaining, and state.
- **Loop 339 shipped:** the schedules retention preview lists per-organization
  audit retention overrides (for example `local 30d`).
- **Loop 340 shipped:** the dashboard application list exports as CSV
  (`/applications/export`, member-scoped) with organization, region, runtime,
  branch, and repository.
- **Loop 341 shipped:** one application's environments export as CSV
  (`/applications/{application}/environments/export`).
- **Loop 342 shipped:** the caller's organizations export as CSV
  (`/organizations/export`) with slug, audit retention, and creation time.
- **Loop 343 shipped:** database backups and pending invitations export as CSV
  (`/databases/{database}/backups/export`,
  `/organizations/{organization}/invitations/export`).
- **Loop 344 shipped:** scheduled task run history exports as CSV
  (`/scheduled-runs/export`).
- **Loop 345 shipped:** the user directory (`/users/export`) and recent audit
  webhook deliveries (`/organizations/{organization}/audit-deliveries/export`)
  export as CSV.
- **Loop 346 shipped:** OpenAPI documents all inventory exports (applications,
  environments, organizations, invitations, deliveries, members, deployments,
  users, tokens, backups, buckets, routes, certificates, runs).
- **Loop 347 shipped:** manual redeliveries appear in the subscription delivery
  list and the organization delivery CSV (`redelivered` / `redelivery failed`).
- **Loop 348 shipped:** queue backlog alert dedupe windows export as CSV
  (`/queues/alerts/states/export`), linked from the queue page.
- **Loop 349 shipped:** full fmt/test pass across all crates (domain 37, control
  plane 97, operator 24, gateway 37, CLI 2, MCP 4, wake proxy 4 = **205**),
  README gateway count corrected, and the queue alert-state export documented
  in OpenAPI.
- **Loop 350 shipped:** `www.` host aliases 308-redirect to the routed apex
  (scheme, port, path, and query preserved; WebSocket upgrades untouched;
  explicit `www` routes win). Docker Hub pulls recovered, so the gateway image
  was rebuilt and rolled; gateway tests are now **41**.
- **Loop 351 shipped:** the full Siren BuildKit build. Installed `buildctl`,
  ran rootless BuildKit + Zot, built the Rust+Node base image, and built the
  complete Siren app through the control plane (`npm ci && npm run build &&
  cargo build --release` → Zot → staging rollout). Found and fixed a real bug:
  the generated Dockerfile never set the bind address, so Laravel Rust listened
  on `127.0.0.1:8000` while the platform probes `0.0.0.0:8080`. The renderer
  now emits `ENV SERVER_HOST=0.0.0.0`, `ENV SERVER_PORT=<port>`, and a recursive
  `chown`; staging runs the built image and serves **200**. The rebake
  succeeded on the next pass: full `npm ci && npm run build && cargo build
  --release` (manifest `sha256:3a26a305…`), image config verified to carry the
  two ENV lines, then staged with the env vars removed. Found a second
  operational gotcha: containerd keeps the old digest under the tag, so a
  same-tag redeploy needs an explicit `crictl pull` (or an image hash) before
  the new image is used.
- **Loop 352 shipped:** removing an env var via the API finally works.
  `PATCH /environments/{environment}` used a JSON merge patch, so keys absent
  from the submitted map were silently kept. The handler now computes a
  deletion-aware merge patch (`env_merge_patch`) that nulls keys present today
  but missing from the new map; two unit tests cover it. Verified live: adding
  `TEST_UNSET=1` then PATCHing without it leaves 20 vars (`APP_URL`,
  `FEATURE_FLAG` intact), and the Deployment drops the key; staging **200**.
- **Loop 353 shipped:** automatic canary analysis and rollback. The gateway now
  attributes responses to the canary (`CanaryFlag` → per-host
  `stratus_gateway_host_canary_requests_total` and
  `..._canary_responses_5xx_total`), and the control plane compares the canary
  error rate with the baseline. `GET /environments/{env}/canary` returns an
  `analysis` block, the canary card shows it, and a minute task
  (`canary_analysis`) aborts a canary whose rate exceeds
  `STRATUS_CANARY_MAX_ERROR_RATE` (default 0.10) over
  `STRATUS_CANARY_MIN_REQUESTS` (default 20), auditing `canary.aborted` with
  `automated: true`. Verified live: 26 canary requests to a broken image gave
  26 5xx → `regressing`; the task cleared the canary and removed its
  Deployment, staging stayed **200**.
- **Loop 354 shipped:** manual builds now tag the image `manual-<deployment
  id>` instead of `manual`, so a rebuild changes the Deployment spec and rolls
  out instead of reusing the node's cached digest. The deploy handler has a
  small `build_tag` helper with a unit test. Verified through BuildKit with a
  tiny Node dummy app (the disk was too tight for a full Rust rebuild):
  deployment 142 pushed `siren:manual-142`, the CR and Deployment took the new
  tag, the rollout succeeded, and `/up` returned `ok`; deployment 143 restored
  the real built Siren image (200).
- **Loop 355 shipped:** canary auto-promote. `POST /environments/{env}/canary`
  takes `auto_promote`; the start handler snapshots the host's canary counters
  (`canaryStartRequests`/`canaryStart5xx`) so the analysis only sees this run,
  and the minute task promotes a healthy canary once it has
  `STRATUS_CANARY_PROMOTE_REQUESTS` (default 100) requests. Promotion sets the
  environment image, clears the canary fields, and audits `canary.promoted`
  with `automated: true`. The dashboard has an auto-promote checkbox and
  status line; the CRD now carries the canary start counters. Verified live
  with `siren:linux`: 105 canary requests (0 errors) → task promoted it, the
  canary Deployment was removed, staging rolled to `siren:linux` (**200**),
  then deployment 144 restored the built Siren image.

- **Loop 394 shipped:** `docs/11-github-previews.md` — webhook endpoints,
  auth, repository matching, preview env vars with defaults, event matrix, and
  a local-sink verification recipe.
- **Loop 393 shipped:** `stratus envs` STAGED column, counted from
  `settings.pending`. Verified 1 → 0 after discard. CLI tests **4**, total
  **282**.
- **Loop 392 shipped:** README refresh (test counts, 229 tools, staging,
  drains, doctor, org secrets, TypeScript client, `/docs`).
- **Loop 391 shipped:** organization secrets on existing environments.
  `staging`, `production`, and `siren-pr-7` carry `spec.organization=local`;
  staging rolled 1/1 and serves 200, the others stayed at 0 replicas. Tests
  **281**.
- **Loop 390 shipped:** staged-change details. The environment banner lists
  the pending keys/sections instead of only a count. Verified with a staged
  change on staging (page 200, prop present) and discarded it. Tests **281**.
- **Loop 389 shipped:** generated TypeScript client. `packages/api-client`
  ships `schema.d.ts` (225 paths) plus `createClient`, `npm run generate`, and
  `npm run typecheck`. Generating it exposed duplicate OpenAPI path keys
  (`/routes/alerts/states`, `/buckets/{bucket}`), now merged. Tests **281**.
- **Loop 388 shipped:** pull-request comments for previews. With
  `STRATUS_GITHUB_TOKEN`, opened/reopened/ready events comment the preview URL
  and close comments removal; `synchronize` stays quiet. Verified against a
  local API sink (paths, auth, bodies) with the preview cleaned up. Tests
  **281**.
- **Loop 387 shipped:** staged-change badge on the application page. Each
  environment shows `<n> staged` when it has pending config. Verified via a
  logged-in session: `{"staging":1}` then `{}` after discard. Tests **281**.
- **Loop 386 shipped:** CLI repo defaults. `.stratus` supplies `env` and
  `api_url` for `deploy`, `logs`, and `env-vars`. Verified from a repo dir and
  from `/tmp` (clear error). CLI tests **3**, total **281**.
- **Loop 385 shipped:** browsable API reference. `/docs` renders the embedded
  OpenAPI document grouped by resource; `/docs/openapi.yaml` serves it for
  tools. No CDN needed. Verified 200s and 200+ operations. Tests **280**.
- **Loop 384 shipped:** organization secrets in the dashboard. The org page
  lists keys, adds pairs, and removes them (dashboard sessions count as
  admins). Verified through a logged-in session: add → key in props, delete →
  empty. Tests **278**.
- **Loop 383 shipped:** fixed snapshot leakage. The raw `config` is no longer
  serialized; API and the deployment page return a masked snapshot and compare
  masks sensitive env diffs. Verified live with `APP_KEY` masked. Tests
  **278**.
- **Loop 382 shipped:** organization-wide secrets. Environments carry
  `spec.organization`; the operator injects `org-<slug>-secrets` lowest, then
  resources, then the env secret. API/CLI/MCP manage them; values live only in
  the Secret. Verified live: hello-org → hello-org-2 on restart, env secret
  overriding org. Also fixed the envFrom precedence. Tests **276**, MCP **229
  tools**.
- **Loop 381 shipped:** promote spec secrets. The doctor warns
  `secret_in_spec`; `POST /secrets/promote` (CLI/MCP) moves those values into
  the Secret and stages the CR removal. `missing_app_key` now accepts a Secret
  key. Verified: deploy 193 dropped the CR copy, the pod still had the key, and
  the doctor went `ok`. Tests **275**, MCP **226 tools**.
- **Loop 380 shipped:** log drains. Applications take a drain URL; a minute
  task pulls new container logs per environment (per-env cursor) and POSTs
  `{application, environment, lines}`. Manual `POST /log-drain/run`; 500 lines
  per run, 900s cap. Verified: 3 lines delivered then 0, and `schedule:run`
  executed `log_drains` successfully. Tests **272**.
- **Loop 379 shipped:** staged secrets stay out of the database. Sensitive
  edits write the Kubernetes Secret immediately, store only
  `pending.secrets: {KEY: true}`, and the deploy drops the CR copy so the
  Secret wins. Verified: pod moved `cr-v1` → `staged-v2` on deploy 192 with no
  secret value in Postgres. Tests **268**.
- **Loop 378 shipped:** masked environment variables. Sensitive keys return
  `••••••••` with a `masked_keys` list (including staged pending values);
  revealing needs manage access and is audited. Verified on staging across API,
  CLI (`--reveal`), and MCP. Tests **266**.
- **Loop 377 shipped:** Slack deployment notifications. Applications take a
  Slack webhook URL; deployment events and the test endpoint post
  `{"text": ...}` without the HMAC signature, and deliveries are logged and
  retried. Verified with a local sink: test message and a `build_failed`
  deployment both delivered. Tests **264**.
- **Loop 376 shipped:** configuration diff in deployment compare. The compare
  endpoint and page list flattened `env.KEY` changes plus sizing/command
  changes, with `available: false` for pre-snapshot releases. Verified 189 → 190
  (same image): `env.APP_ENV`, `env.NEW`, and `healthPeriodSeconds` diffs.
- **Loop 375 shipped:** deployment config snapshots and config-aware
  rollback. `roll_out` returns the applied config and the job stores it on the
  deployment; manual and automatic rollbacks restore it with the image.
  Verified: 185 snapshot 3 → 186 at 7 → rollback 188 restored 3. Fixed a
  stale-row bug in `start_deployment` (deployment 187) that skipped the staged
  snapshot.
- **Loop 374 shipped:** staged rollout settings. `resources`, scheduler
  commands, deploy commands, awake windows, health probes, and CPU/memory
  sizing now wait for deploy; scaling and edge switches (replicas, autoscaling,
  scale-to-zero, approval, CIDRs, rate limits, HTTPS, headers) still apply
  immediately. Verified: force_https applied while health/sizing stayed pending;
  deployment **184** applied them and cleared the patch.
- **Loop 373 shipped:** staged environment variables. Edits land in
  `settings.pending` (a merge patch), the API exposes `effective`/`pending`/
  `summary`, `GET|DELETE /environments/{env}/pending` shows and discards them,
  and deploy applies the patch with the image in one CR patch (deploy commands
  receive the staged env). Verified live with deployment **183**: CR and pod
  stayed on the old value until deploy, then moved together and the patch
  cleared. Control-plane tests **143**, total **260**.
- **Loop 372 shipped:** environment doctor. `GET
  /environments/{env}/doctor` evaluates the runtime-spec rules (debug on,
  missing APP_KEY, DB search without Postgres, SERVER_HOST, database queues
  with replicas, broadcast log with Reverb, ephemeral disk, proxy trust) with
  dashboard/CLI/MCP surfaces. Verified: staging `ok`; a throwaway env produced
  three blockers and `stratus doctor` exited **1**; the replica warning exited
  **0**. Control-plane tests **137**, total **254**, MCP **225 tools**.
- **Loop 371 shipped:** cache purge by URL. `POST
  /environments/{env}/purge-cache?path=/blog?page=2` stamps
  `stratus.dev/cache-purge-path` + `-at`; the gateway removes that key and its
  canary variant. Verified: one URL `removed=1` while neighbours stayed `hit`,
  MCP path purge, full purge still wins, **422** on bad paths. Gateway tests
  **46**, total **248**.
- **Loop 370 shipped:** deploy-hook rate limiting. Each hook has a one-minute
  window (10 requests by default, `STRATUS_DEPLOY_HOOK_RATE_LIMIT`); the 11th
  answers **429** with `Retry-After`, and every answer carries
  `x-ratelimit-limit`/`x-ratelimit-remaining`. Verified live: 10 paused-guard
  **409**s then a **429** with `retry-after: 59`. Control-plane tests **130**,
  total **242**.
- **Loop 369 shipped:** gateway cache tags. Cached responses are indexed by
  `Cache-Tag`/`Cache-Tags`; `POST /environments/{env}/purge-cache?tag=...`
  stamps `stratus.dev/cache-purge-tag` and the gateway purges only that host's
  tagged entries. Verified: tag purge `removed=1` with other tags still `hit`,
  invalid tag **422**, full purge still works, MCP tool path confirmed. Gateway
  tests **45**, total **241**.
- **Loop 368 shipped:** gateway cache purge. `POST
  /environments/{env}/purge-cache` stamps an annotation; the gateway purges
  that host's entries and also purges automatically when `spec.image` changes.
  Verified with a throwaway cacheable app: miss → hit → purge (`removed=1`) →
  miss. Gateway tests **42**, MCP **224 tools**. The gateway image was rebuilt
  and imported. While cleaning up, `crictl rmi --prune` removed `siren:linux`
  while production/PR 7 were asleep, so wake failed with `ErrImagePull`; the
  tag was re-pointed to the `manual-180` digest and both hosts returned 200.
  The gotcha is documented below.
- **Loop 367 shipped:** public deploy hooks (Laravel Cloud/Vercel/Coolify
  parity). Per-environment token, `GET/POST/DELETE
  /environments/{env}/deploy-hook`, public `POST /api/webhooks/deploy/{token}`,
  CLI/MCP/dashboard, same deploy guards. Verified: bad token 404, valid token
  queued deployment 182, revoke invalidates the URL. Tests **236**, MCP **223
  tools**.
- **Loop 366 shipped:** Laravel Cloud parity for Reverb. Inject `PUSHER_*`
  alongside `REVERB_*`, add optional allowed origins (normalized to the Origin
  host; API/CLI/MCP/dashboard), and record the per-environment topology
  decision in ADR-0006. Verified live: evil origin rejected with 4009, both
  allowed origins got `connection_established`. Tests **234**.
- **Loop 365 shipped:** dashboard import-preview parity for Reverb. The
  preview lists the CR, host, fallback note, replicas, and existence, and the
  summary includes the Reverb count. Verified via the web preview endpoint.
  This completes the managed Reverb surface.
- **Loop 364 shipped:** `stratus app-import` reports Reverb counts in the dry
  run and execute summaries. Verified with the Siren manifest.
- **Loop 363 shipped:** import-preview parity for Reverb. The dry run lists the
  planned CR, host, `host_conflict`, replicas, and `exists`; a host conflict
  does not block the import because execution falls back. Verified on the
  Siren manifest. Tests stay **232**.
- **Loop 362 shipped:** Reverb in export/import. Exports carry `reverbs`
  (`environment`, `hosts`, `replicas`, no secret); imports strip the source
  `REVERB_*` variables, try the exported host, fall back on **409**, and
  increment the import response's `reverbs` count. Application deletion removes
  each environment's Reverb CR. Verified live: export listed staging; a minimal
  import created a fresh-key CR at `ws.reverb-import-staging.siren.local`
  (health OK); deleting the app removed it. Tests **232**.
- **Loop 361 shipped:** unique Reverb hosts. `attach` lists existing `Reverb`
  CRs, returns **409** when an explicit host is claimed, and falls back to
  `ws.<env>.<base>` when the short host is taken. Verified live with a throwaway
  clone: conflict **409**, auto-host `ws.host-test.siren.local` (health OK), and
  delete cleaned the CR/pods. Tests **231**.
- **Loop 360 shipped:** Reverb lifecycle safety. Deleting an environment now
  removes `<env>-reverb`; an hourly `prune_reverbs` task plus
  `POST /api/reverbs/prune` (CLI `stratus reverb-prune`, MCP `prune_reverbs`)
  sweeps orphans; cloning an environment strips the copied `REVERB_*` vars and
  provisions a clone-specific CR with fresh credentials and
  `ws.<clone>.<base>` host. Verified live: ghost prune, clone health OK, clone
  delete removed its CR/pods. Tests **229**, MCP **220 tools**.
- **Loop 359 shipped:** managed Reverb provisioning. `POST
  /environments/{environment}/reverb` reads the environment image and deploy
  command, derives `/usr/local/bin/{binary}`, reuses or mints
  `REVERB_APP_ID/KEY/SECRET`, creates `<environment>-reverb`, and injects
  `BROADCAST_CONNECTION=reverb` plus `REVERB_*`/`VITE_REVERB_*`. `DELETE`
  removes the CR and every injected variable. The dashboard environment page
  shows the state with an enable/disable form; the CLI adds `stratus reverb`
  and MCP adds `get_reverb`/`enable_reverb`/`disable_reverb`. Verified live on
  staging attach → detach → attach. Tests **227**, MCP **219 tools**.
- **Loop 358 shipped:** the repo is published and CI is green. The first push
  exposed four issues: `dtolnay/rust-toolchain@1.100.1` does not exist (the
  action has `1.100`), the operator did not compile (the loop-355 canary fields
  were missing from two `EnvironmentSpec` literals), the control plane had 123
  clippy warnings under `-D warnings` (95 needless borrows) and the operator
  8, and the YAML job's Ruby `puts "ok #{f}"` was truncated because `#` starts
  a YAML comment in a plain scalar. All fixed; CI is green. The Siren app moved
  to the `laravel-rust` repository root, so the build source and docs paths
  were updated.
- **Loop 357 shipped:** the platform now defaults the pre-rollout command for
  platform-built images. `BuildSpec` exposes `install_path`/`deploy_command`/
  `start_command`, `BuildPlan` carries `deploy_command`, and the deploy job
  uses it when the environment has no explicit command (prebuilt images still
  require one because their binary layout is unknown). The runtime spec paths
  are now `/usr/local/bin/{binary}` (deploy and start); the build-plan API
  returns `deploy_command`. Staging keeps the explicit
  `/usr/local/bin/siren migrate --force` for its prebuilt image.
  **Discovered:** the control plane has **no Reverb provisioning** — only the
  operator and gateway handle a `Reverb` CR, and `siren-reverb` was created
  manually. That is the next real M1 gap.
- **Loop 356 shipped:** Siren upgraded to `laravel-rust 0.2.0` (the
  `laravel-rust-reverb` 0.2.0 source is byte-identical to 0.1.4) and redeployed
  through the platform. The full BuildKit build produced `siren:manual-180`;
  it needs ~12 GB of headroom, so local caches were cleaned first
  (`cajonvegano/.npm-cache`, `audio-dev/build`, knopman `.pnpm-store`/vendor/
  dist). Found a path mismatch: the generated image installs
  `/usr/local/bin/{binary}` while the runtime spec and Reverb CR use
  `./{binary}`. Staging's deploy command is now
  `/usr/local/bin/siren migrate --force` (deployment 181 ran migrations and
  rolled out) and the Reverb CR uses
  `/usr/local/bin/siren reverb:start` (3/3, `/up` `{"health":"OK"}`).
  Prod/PR 7/staging/HTTPS are **200**.

**Resume checklist**

1. Read this file, then `kubectl get pods`, `pgrep -fl stratus`, the four
   port-forwards (55432, 56379, 18084, 18443), and `df -h /`. If the gateway
   URLs return `000`, restart the 18084/18443 forwards; they can drop between
   sessions. Confirm `docker ps | grep stratus-zot` and
   `curl -s http://127.0.0.1:5050/v2/_catalog` (Zot data is on the external
   SSD; the catalog must list `siren` and `stratus/rust`).
2. Confirm `/tmp/stratus-{control-plane,operator,cli,mcp}` and
   `/tmp/stratus-token` exist; rebuild any that are missing. Build with
   `scripts/build-watchdog.py`; the shared target was removed, so the first
   build is cold.
3. Start the control plane and operator detached with `nohup ... >/tmp/<name>.log 2>&1 &`
   (never the shell tool's background mode — `opencode run` waits on tracked
   jobs). Reuse a running service first. Use:
   - `nohup /tmp/start-cp-keyfile.sh >/tmp/stratus-cp-nohup.log 2>&1 </dev/null &`
     (key file `/tmp/stratus-key`, same key material as `/tmp/start-cp.sh`)
   - `RUST_LOG=info STRATUS_SECRET_KEY_FILE=/tmp/stratus-key nohup /tmp/stratus-operator >/tmp/stratus-operator.log 2>&1 </dev/null &`

   Verify `/api/health` and exactly one operator process.
4. Re-run the live checks before changing code: prod/staging/HTTPS, API
   401/200, health, zero Jobs/managed resources.
5. Pick one candidate from **Next loop candidates (post-596)**.

### New session bootstrap (loop 597+)

Start a fresh session in this directory and send exactly this:

> Read `AGENTS.md` and `docs/08-current-state.md`, then `docs/09-session-performance.md`.
> Run the resume checklist and the live checks before changing code, report the
> results, and continue from **Next loop candidates (post-596)**.
> Git-source builds run in an in-cluster Job with a shared BuildKit cache and
> optional remote builder; GitHub/GitLab/Bitbucket connect via token or OAuth
> with repo pickers and webhooks; Forge/Heroku/Laravel Cloud import; OIDC SSO,
> SAML (SP/IdP initiated, SLO, Redirect/POST), and SCIM 2.0 users/groups; the
> built-in role set plus named custom roles; organization/application/
> environment-scoped tokens; session revocation; secrets sealed at rest with
> rotation and a mounted key file; audit records client IP/user agent; the
> gateway enforces blocked paths and body limits; preview resources are
> per-resource opt-in; and the CLI/MCP cover the maintenance, role, token,
> preview, and audit surfaces; custom roles carry explicit permission sets
> through API/CLI/MCP/dashboard; the audit log needs `audit:read`; the chart
> installs and upgrades (init-container migrations, release-scoped names); the
> sealing key can be a Vault Transit ciphertext; CI emits a CycloneDX SBOM;
> `make ci` mirrors the workflow locally; `make doctor` checks the stack;
> `make dev`/`make dev-stop` run it; `make preflight` and `docs/12` cover an
> install; ADR-0008 covers distribution; the SDK has 232 models / 271 typed
> methods; search honors app grants; and dashboard login is per-IP throttled.
> The remaining work is install/publishing, public ACME/DNS, bundled MySQL/SQS,
> ECR refresh, keyless cosign, multi-cluster, Terraform, BuildKit-under-gVisor
> and egress hardening, and multi-node HA, so report before starting one.
> gVisor `runsc` is installed in the dev kind node with `RuntimeClass/gvisor`.

Do not carry this session forward. Everything needed is in the three files
above; a fresh session starts at ~10k tokens instead of thousands of messages.

For unattended runs, `scripts/ralph.sh` sends that bootstrap automatically in
one fresh session per loop. `--for 1h` runs back-to-back until the one-hour
deadline; the default per-iteration cap is 3600 s and a no-commit iteration
stops the loop. See `docs/09-session-performance.md` → **Ralph mode**.

- Binaries in `/tmp` are built from the current source: control plane,
  operator, CLI, MCP. The gateway image was rebuilt and imported; it runs
  response caching, TLS termination, Basic-auth enforcement, gzip compression,
  and per-host request/5xx/wake metrics.
- Tests: **389** total (domain 37, control plane 250, generated Rust client 5,
  shared secrets 10, operator 28, gateway 47, CLI 4, MCP 4, wake proxy 4).
  MCP exposes **276 tools**.
- Cluster: production/staging/PR 7 return **200** over HTTP; HTTPS on
  `18443` serves the same; Reverb 3/3; API auth 401/200; dashboard login.
- No test CRs, Jobs, or pods remain; no preview branches linger.
- Disk: **~7.3 GB free** after removing the build targets at this handoff.
  Rebuild cold with the watchdog before starting a loop; prune Docker images
  or use the external target if it drops below ~4 GB.
- Scheduled maintenance runs at 03:00 (audit), 03:02 (audit checkpoint), 03:05 (idempotency keys),
  03:15 (deployment history), 03:30 (previews), 03:45 (certificate renewal),
  04:00 (backup verification),
  04:15 (backup alerts), 04:30 (certificate expiry alerts), 04:45 (token
  expiry alerts), 05:30 (domain verification), 05:45 (stalled domains), 08:30
  (approval reminders), every minute (queue
  autoscale), every five minutes (abandoned deployments, queue depth
  sampling/alerts, environment health + alerts, cache stats, cache auto-upsize,
  audit webhook dispatch), hourly at :05 (usage collection), hourly at :35
  (ECR token refresh), 09:00 (usage digest), and 01:00 (per-database
  `pg_basebackup`).
- cert-manager v1.17.1 is installed in the `cert-manager` namespace with a
  `stratus-ca` ClusterIssuer; the control plane runs with
  `STRATUS_CERT_MANAGER_ISSUER=stratus-ca`.
- Mail: the control plane runs with `MAIL_MAILER=log` locally, so invitation,
  deployment, approval, usage-alert, and digest emails appear in
  `/tmp/stratus-control-plane.log` (the screen command redirects stdout there).
  Set `MAIL_MAILER=resend` and
  `RESEND_API_KEY` to deliver them; `APP_URL` is used in email links.
- **Resumed after compaction at loop 170.** Loops 170-200 shipped backup
  failure alerts, queue pause/resume/bounds/history/alerts/purge,
  scheduler run-now, cache key browsing/value preview/history, configurable
  usage alerts and forecasts, deployment-history retention/comparison,
  database tables/activity/extensions/maintenance, notification
  retry/log/test, bucket previews/copy/move/prefix-delete, per-environment
  security headers, IP allowlists, rate limits and HTTPS redirects,
  environment uptime history, self-service password change, read-replica
  promotion, failed-job visibility/retry, slow-query rankings, cache pattern
  delete, backup cloning, the deployment comparison page, domain certificate
  status, notification delivery filters, application export, scheduled S3
  exports, database query termination, and application import (with managed
  resources), domain/bucket import, import dry-run, bucket credential rotation,
  dashboard domain verification, per-organization usage exports/history,
  credential-less bucket import, bucket credential health, bulk failed-job
  retry, a gateway route table with TLS/domain state and per-host issuance,
  scheduled task history, and authorization coverage fixes (deployments,
  buckets, app creation, admin-only user/token management, DB restore, and
  organization/audit authorization), a dashboard import preview/confirm flow,
  route-table filters, scheduled task run-now, failed-job purge, slow-query
  reset, bucket copy/move UI, notification CSV export, route certificate removal,
  route table pagination, deployment log search, environment variable and
  secret-name diffing, preview metadata in the export manifest, per-host gateway
  traffic with history sparklines, CSV export, wake history, 5xx counts,
  threshold alerts with per-application limits, delivery history, and test
  sends, deployment log context, a PostgreSQL parameter editor with change
  history, queue scale hints with drain forecasts and backlog CSV export, global search, and presigned
  bucket downloads and uploads, queue backlog CSV export, deployment durations
  with summaries, gateway gzip, metric sample retention, and a `/` search
  shortcut, deployment duration CSV export, route alert state visibility, and
  admin clearing of dedupe windows, a schedules-page retention form, p50 duration
  metrics, preview-skipping imports, clear-all for alert windows, and duration
  histograms. Final verification: prod/staging/HTTPS **200**, API **401/200**,
  `/api/health` **200**, all tests **191/191**, zero Jobs and managed test
  resources, tree clean.
- **Loop 394 complete; no in-flight work.** Tests **282**, MCP **229 tools**,
  disk **~9 GB host / 8 GB VM free**, tree clean. `main` is at `dd62f78`
  (pushed); the gotcha, handoff and inventory commits are local docs-only
  commits. **Rebuild
  `/tmp/stratus-operator` from source before restarting it** — the running
  binary predates the loop-355 canary fields. Start loop **395** in a
  **fresh session** using the bootstrap above, then read this file,
  `kubectl get pods`, host processes, port-forwards (55432, 56379, 18084,
  18443), and disk. **Control-plane restart gotcha:** `screen -S stratus-cp -X quit` does
  not kill the exec'd binary; `kill <pid>` it first, then start a new
  `screen -dmS stratus-cp …`, and never `cp` over `/tmp/stratus-control-plane`
  while it runs (the old process dies and the copy can be corrupt). Verify the
  new pid and `/api/health` after every restart. The
  control plane currently runs inside a detached `screen` session
  (`screen -S stratus-cp -X quit` stops it); plain `nohup … &` was reaped
  between some tool calls even with `disown`, so restart it under
  `screen -dmS stratus-cp …` if it is not running.
  `/tmp/stratus-{control-plane,operator,cli,mcp}` and `/tmp/stratus-token`
  are current. Production may be scaled to zero
  (8 running pods); an HTTP request wakes it.
- Docker gotcha: a stale `layerdb` entry blocked the rust base image pull. It
  was cleared from the VM mount namespace:
  `docker run --rm --privileged --pid=host --entrypoint nsenter kindest/node:v1.32.2 -t 1 -m sh -c 'mv /var/lib/docker/image/overlay2/layerdb/sha256/<hash> …bak'`.
  The rust builder image is pruned again; **re-pull `rust:1.100-bookworm`
  before the next gateway image build**.
- **Docker Hub is blocked in this environment.** Pulls such as
  `minio/minio`/`minio/mc` are denied; do not depend on new Hub images. The
  rust/kind/gateway images already present are enough. Presigned URL correctness
  is covered by the AWS SigV4 vector test in `services/s3.rs` (the AWS sample
  secret uses `/`, not `+`).
- **Live gateway metrics ports** were added by hand to an older install:
  `kubectl patch deploy stratus-gateway` adds the `metrics` container port
  (9090), and the Service needs `metrics` 9090. The Helm chart now declares both.
- **Migrations:** `laravel` CLI is not installed. Run
  `cargo run -- migrate --force` from `apps/control-plane` with `APP_KEY`,
  `DATABASE_URL`, and `REDIS_URL` set (or reuse the running control-plane env).
- **Disk after a gateway build:** run `docker builder prune -f` and
  `docker system prune -f`; the builder cache can consume ~0.9 GB.
- Gateway image rollout: `docker save gateway:linux | docker exec -i
  stratus-control-plane ctr -n k8s.io images import -`, then
  `kubectl rollout restart deploy/stratus-gateway` and restart the 18084/18443
  port-forwards. If the node says no space, delete stale `/var/tmp/*.tar` and
  `crictl rm` exited containers; `crictl rmi --prune` also helps.
- **Point-in-time recovery** is live: every Database pod archives WAL to its own
  `<name>-wal` PVC (2 Gi, RWO) with `archive_timeout=30`, a `<name>-pg-hba`
  ConfigMap allows cluster replication, and a 01:00 CronJob takes
  `pg_basebackup` (keeps 2 bases, prunes WAL after 7 days).
  `POST /api/databases/{db}/restore-to-time` (CLI `database-restore-time`, MCP
  `restore_database_to_time`) needs a target at least **60 seconds old**; too
  recent → **422**. Targets with no archived WAL after them still fail
  (`recovery ended before configured recovery target was reached`).
- **Per-domain TLS**: `GATEWAY_TLS_CERT_DIR=/certs` with `<domain>.crt`/`.key`
  pairs; exact SNI, then wildcard, then the default cert. Chart key:
  `gateway.tls.certificatesSecret`. Local-CA issuance is automatic; with
  `STRATUS_CERT_MANAGER_ISSUER` set, the control plane drives cert-manager
  instead.
- **Dashboard auth**: users log in with email + password (bcrypt); sessions
  carry the user, so org roles and membership-scoped views apply; users may
  enable email two-step verification, HMAC-signed notification webhooks with signature-preserving
retries, cache memory auto-upsize, certificate expiry alerts, environment health
alerts (with recovery notifications), daily scheduled replica scaling,
idempotent application, deploy, and managed-resource creation, distinct
create/update audit events for managed resources, 30-day idempotency-key
retention, system-actor attribution for scheduled and deploy work,
per-resource activity timelines on the database/cache/queue pages, and audit
events for database-user credential changes, and downloadable resource activity
CSVs on every resource page, including environments, from the CLI and MCP, and
manual audit-webhook redelivery, application-change audit, a self-service
account activity trail, per-organization audit retention, actor filters on
audit webhooks, an organization-wide activity timeline, inline webhook
editing, API token expiry reminders, and organization activity from the CLI
and MCP, token-expiry and token-staleness visibility on the tokens page, and
per-host route activity, deployment approval reminders, and a waiting-time
badge for unapproved deployments, environment health/event CSV exports, and
audit log pagination, wildcard audit filters, slow-query/key CSV exports, and
timeline-to-audit-log links, automatic domain verification, domain lifecycle
audit, org resolution for domain events, verification emails, stalled-domain
alerts, domain check timestamps, OpenAPI coverage for the new exports, and a
route-table CSV, wildcard subject filters, host activity from the CLI/MCP, and
member-list CSVs, a token inventory CSV, a deployment history CSV, and a bucket
list CSV, a certificate inventory CSV, and organization retention overrides in
the retention preview, application and environment inventories, and an
organization list CSV, backup/invitation/run/users/delivery CSVs, OpenAPI for every export, and
redeliveries in delivery history, a queue alert-state CSV, and a full release
hygiene pass.
  `STRATUS_DASHBOARD_PASSWORD` remains a legacy full-access fallback.
- **Disk trap:** stale `CARGO_TARGET_DIR` dirs (`.../opencode/loop*`) can reach
  1-2 GB each; delete them after copying a binary.

## What Stratus is

Self-hosted, Apache-2.0 Laravel Cloud. Laravel Rust control plane + Rust
operator, gateway, CLI, and MCP server on Kubernetes. v0.1 supports Laravel
Rust apps only; **Siren** is the acceptance tenant.

Repository: `/Users/ignaciofalk/dev/personal/laravel-oc`
Git is initialized (`git log` for history; the tree is clean).

## Running services

Kind cluster `stratus`, context `kind-stratus`, single node.

| Component | Where | Notes |
|---|---|---|
| control plane | host process `/tmp/stratus-control-plane` | cwd **`apps/control-plane`**, port 8000 |
| operator | host process `/tmp/stratus-operator` | kubeconfig from host |
| gateway | `default/stratus-gateway` | service :80 + :443 (TLS), port-forwards 18084/18443 |
| Postgres | `default/stratus-postgres` | PVC, port-forward 55432 |
| Valkey | `default/stratus-valkey` | port-forward 56379 |
| Siren staging | `default/staging` | 1 replica, host `staging.siren.local` |
| Siren production | `default/production` | scale-to-zero, host `127.0.0.1` |
| Preview PR 7 | `default/siren-pr-7` | scale-to-zero |
| Reverb | `default/siren-reverb` | **3 replicas**, hosts `ws.siren.local` + internal gateway |
| Smoke | `default/smoke` | operator fixture |

Host processes and port-forwards are started manually; see **Restart** below.

## URLs

- Dashboard: `http://127.0.0.1:8000/`
- API: `http://127.0.0.1:8000/api/...`
- Health: `http://127.0.0.1:8000/up`, gateway `http://127.0.0.1:18084/healthz`
- Production Siren: `http://127.0.0.1:18084/siren`
- Staging: `http://staging.siren.local:18084/siren` (`make hosts` adds the entry)
- PR 7: `http://pr-7.siren.local:18084/siren` (hosts entry needed)
- Reverb WS: `ws://ws.siren.local:18084/app/siren-key?...` (hosts entry needed)

Hosts entries:

```
127.0.0.1 siren.local staging.siren.local pr-7.siren.local ws.siren.local
```

Without entries, use curl with `Host:`.

## Auth (important)

API auth is **enabled** (`STRATUS_AUTH_REQUIRED=true`). API routes require a
bearer token; webhooks are excluded.

The dashboard is gated by `STRATUS_DASHBOARD_PASSWORD`. The dev value lives in
`/tmp/start-cp.sh` (not committed); a fresh value only forces a re-login. `/login` sets a session cookie; `/logout` clears it. Unset the
variable to leave the dashboard open in local development.

- Dev token: `/tmp/stratus-token` (contents `stratus_...`). If lost, recreate:
  `TOKEN=stratus_resume_$(openssl rand -hex 12)`, insert
  `shasum -a 256` of it into `api_tokens (name, token_hash, scopes)` with
  `read,write`, and write `$TOKEN` to `/tmp/stratus-token`.
- Token names in DB: `dev`, `cli-token`, `resume542`, `resume779` (recreated
  on 2026-12-16 after `/tmp/stratus-token` went missing)
- If the token is lost:
  - restart without `STRATUS_AUTH_REQUIRED`, or
  - clear the table (`DELETE FROM api_tokens;`) and bootstrap a new token via
    `POST /api/tokens` while the table is empty.
- CLI/MCP: `export STRATUS_TOKEN=$(cat /tmp/stratus-token)`.
- Dashboard: `http://127.0.0.1:8000/login`, password from
  `STRATUS_DASHBOARD_PASSWORD` (dev value in `/tmp/start-cp.sh`).
- Tokens default to `read,write`; `read` tokens get **403** on writes and token
  management. `stratus auth --scope read` creates a read-only token.

## BuildKit full build setup

Zot and rootless BuildKit are not part of the kube cluster; start them on demand.
`buildctl` is installed at `/opt/homebrew/bin/buildctl`.

```sh
cat > /tmp/buildkitd.toml <<'TOML'
[registry."host.docker.internal:5050"]
  http = true
  insecure = true
TOML

docker run -d --name stratus-zot -p 5050:5000 ghcr.io/project-zot/zot:latest
docker run -d --name stratus-buildkit --privileged -p 127.0.0.1:1234:1234 \
  -v /tmp/buildkitd.toml:/etc/buildkit/buildkitd.toml:ro moby/buildkit:rootless \
  --addr tcp://0.0.0.0:1234 --config /etc/buildkit/buildkitd.toml \
  --oci-worker-no-process-sandbox

# Rust + Node base image (1.16 GB), pushed to Zot
docker build -t localhost:5050/stratus/rust:1.100-trixie deploy/images/rust
docker push localhost:5050/stratus/rust:1.100-trixie
docker rmi localhost:5050/stratus/rust:1.100-trixie   # free the local copy

# lean source copy (the repo's target/node_modules are huge)
rsync -a --exclude target --exclude node_modules --exclude .git \
  ../laravel-rust/ /tmp/siren-build-src/
```

Start the control plane with:

```sh
STRATUS_BUILDKIT_ADDR=tcp://127.0.0.1:1234 \
STRATUS_BUILD_IN_CLUSTER=auto \
STRATUS_SOURCE_ROOT=/tmp/siren-build-src \
STRATUS_BUILD_BASE_IMAGE=host.docker.internal:5050/stratus/rust:1.100-trixie
```

Then `POST /api/environments/staging/deploy` with `{}` builds, pushes to Zot,
and rolls the environment. A cold build needs ~5 GB of VM headroom and ~14 min;
the kind node volume (~9 GB) and Zot (~2 GB) leave little slack on this machine.
Staging's env carries `SERVER_HOST=0.0.0.0` and `SERVER_PORT=8080` from loop 351.

> **Pass complete; compaction ready.** All fleet-loop work is committed and
> pushed; CI/doctor are green; the tree is clean. Start the next pass from the
> resume prompt.

## Resume prompt (after compaction)

Read `AGENTS.md`, this file, then `docs/09-session-performance.md`. Run the
restart recipe and live checks below. Current state: 6 default pods, deployment 250 on
staging (`host.docker.internal:5050/siren:manual-250`, laravel-rust 0.4.0),
production at 0, 0 Jobs/approvals, CI/doctor green (last run loop 807), disk ~4.4 GB free on the
host, Zot restored on `127.0.0.1:5050` with `stratus/php` 8.5/8.6 FPM + Octane
tags (PHP 8.6 default promoted loop 808). The
dashboard deliverables are complete (loops 705 and 735), and the local-image
harness covers external Postgres, bundled CNPG (633), the bundled Zot registry
(737), and BuildKit (738). The chart also has an opt-in admission-time image
policy for tenant pods (loop 758), preflight checks the kubelet pod pids limit
(loop 760), the control-plane Postgres has a backup/restore script with a
live restore drill (loop 761), and `/metrics` exposes Postgres connection
saturation with a PrometheusRule alert (loop 762), the fleet load
rehearsal plus per-token concurrency fix (loop 763), the per-cluster
capacity plan with `scripts/capacity-plan.py` (loop 764), and the operations
runbook rehearsals in `docs/36-operations-runbook.md` (loop 765), and the
organization webhook delivery retry fix (loop 766), image digest pinning and
upgrade-path documentation (loop 769), and SBOM/secret-scan/release bundle
attachment to chart and provider packaging (loop 770), the Siren 0.4 live
rollout (loop 779), the v0.1 → v0.2 upgrade rehearsal (loop 771), and the
Laravel PHP runtime Phase 0 abstraction (loop 780), Phase 1 base image
matrix (loop 782; local Zot now carries the trixie PHP tags, loop 853), Phase 2
build plan/Dockerfile (loop 783), and Phase 3 runtime entrypoint (loop 784).
Loop 796 shipped the Laravel PHP monorepo root-directory fixture
(`root_directory` build-plan/Dockerfile/detection + live in-cluster deploy),
and loop 808 verified `stock-laravel` on PHP 8.6.0 and promoted 8.6 to the
default runtime version. Loop 810 rebuilt/rolled the dev gateway image with
the loop-786 `waking` fix and proved `sleepTimeoutSeconds: 5` scale-to-zero
wake on the Octane and FPM PHP 8.6 fixtures. Loop 814 added the PHP
missing-`APP_KEY` deploy preflight (422 before enqueueing, matching the PHP
doctor), loop 815 extended it to organization/attached-resource
`envFrom` secrets and pending staged env changes, loops 817/819 closed the
8.5/8.6 FPM/Octane stock-fixture matrix, loop 820 live-verified the PHP
doctor `laravel/reverb` repository-fact check via the local GitHub stub, and
loop 821 live-verified the PHP fixture custom domain with local-CA TLS
(`stratus-ca`) and HTTPS routing through the gateway (fixing cert-manager
target-Secret cleanup on domain delete and certificate removal in the app
delete cascade), loop 822 live-verified environment `forceHttps` on a
custom domain through the gateway (HTTP 308 to HTTPS, `X-Forwarded-Proto:
https` honored, HTTPS 200 with the local-CA certificate, toggle off restores
HTTP 200), loop 823 fixed and live-verified the `www.`→apex plus `forceHttps`
single-hop redirect, loop 824 ran the full `make ci` gate with the SSD
target to confirm fmt/clippy/test parity (all checks passed, no drift), and
loop 825 covered HTTPS `www.<apex>` custom-domain certificates (apex cert
SANs include the `www.` alias, gateway SNI serves the apex cert for
`www.<apex>`, live throwaway cert + HTTPS redirect verified and cleaned up).
loop 826 made the repository public and published multi-arch images to GHCR
(`ghcr.io/flakolefluk/stratus/*`), resolving the registry/publishing decision
and restoring GitHub Actions. Next unblocked candidates: keyless cosign
signing/verification in the Images workflow plus chart OCI publishing to
`ghcr.io/flakolefluk/stratus/charts`, and an install rehearsal from the
published GHCR image defaults with pinned digests. Remaining blockers are
host/HA/DNS-01/keyless-identity decisions (fresh-host acceptance, multi-node
HA, DNS-01 credentials, Zot/BuildKit install-path decision); if nothing new
is unblocked, reply `NO_UNBLOCKED_CANDIDATES` and edit no files.
Keep the 750k stop rule in mind.

## Restart recipe

```sh
orb start   # if OrbStack stopped

kubectl port-forward svc/stratus-postgres 55432:5432 &
kubectl port-forward svc/stratus-valkey 56379:6379 &
kubectl port-forward svc/stratus-gateway 18084:80 &
kubectl port-forward svc/stratus-gateway 18443:443 &   # optional, TLS

# control plane (must run from the app directory for views/public assets)
# Secret values are not committed. Reuse /tmp/start-cp.sh on the dev machine,
# or pass fresh dev values; a new APP_KEY only invalidates encrypted
# sessions/tokens.
cd apps/control-plane
APP_NAME=Stratus APP_ENV=production APP_DEBUG=false \
APP_URL=http://127.0.0.1:8000 \
APP_KEY='<base64 app key — see /tmp/start-cp.sh; not committed>' \
DATABASE_URL='postgres://postgres:postgres@127.0.0.1:55432/stratus' \
REDIS_URL='redis://127.0.0.1:56379' \
STRATUS_BASE_DOMAIN=siren.local STRATUS_DEFAULT_REGION=local \
STRATUS_REGISTRY=host.docker.internal:5050 STRATUS_NAMESPACE=default \
STRATUS_BACKUP_RETENTION=2 STRATUS_AUTH_REQUIRED=true \
STRATUS_AUDIT_RETENTION_DAYS=90 \
STRATUS_IDEMPOTENCY_RETENTION_DAYS=30 \
STRATUS_TOKEN_EXPIRY_ALERT_DAYS=7 \
STRATUS_APPROVAL_REMINDER_HOURS=12 \
STRATUS_PREVIEW_TTL_DAYS=7 \
STRATUS_QUEUE_REDIS_URL='redis://127.0.0.1:56379' \
STRATUS_DASHBOARD_PASSWORD='<dashboard password — see /tmp/start-cp.sh>' \
GITHUB_WEBHOOK_SECRET='<github secret>' GITLAB_WEBHOOK_SECRET='<gitlab secret>' \
STRATUS_PREVIEW_HOST_SUFFIX=siren.local STRATUS_PREVIEW_URL_PORT=18084 \
STRATUS_PREVIEW_URL_SCHEME=http STRATUS_PREVIEW_IMAGE=siren:linux \
STRATUS_PREVIEW_BASE_ENV=production RUST_LOG=info \
# Run this as a harness background tool command (background: true).
exec /tmp/start-cp-keyfile.sh

# operator (same sealing key as the control plane)
# Run as a harness background tool command (background: true):
RUST_LOG=info STRATUS_SECRET_KEY_FILE=/tmp/stratus-key exec /tmp/stratus-operator
```

`/tmp/start-cp-keyfile.sh` reads the same key material from `/tmp/stratus-key`;
recreate that file from `/tmp/start-cp.sh` if it is missing. `screen` and plain
`nohup … &` children were reaped between tool calls in this harness; do not
rely on them.

Binaries live in `/tmp`; build targets were removed to save disk. Rebuild with
`cargo build --manifest-path ...` if `/tmp` is lost.

Frontend assets exist at `apps/control-plane/public/build`; `node_modules` is
installed. Rebuild with `npm run build` after changing `resources/js`.

## Test counts

- Domain **37**
- Control plane **49**
- Operator **22**
- Gateway **36**
- CLI **2**
- MCP **4**
- Wake proxy **4**
- **Total 154**

## Implemented

**Control plane**
- Applications (with optional `Idempotency-Key` replay), environments (create/update/delete/clone), previews, deployments
- Environment provisioning into CRs; global-slug collision guard
- Deploy API (prebuilt or BuildKit), rollback to latest or a specific release, restart, cancel, failure reasons; `Idempotency-Key` replays the original deployment (unique per environment) and CLI/MCP pass it
- Deployments: image/digest persistence, details, release history
- Domains add/remove (updates Environment hosts)
- Databases, caches, queues APIs; database backups, restore, retention, cleanup; database/cache pause/resume
- GitHub and GitLab preview webhooks
- Env secrets (write-only K8s Secret), secret key list/merge/remove, linked
  resource secrets, and non-secret environment variables (list/merge/remove API, CLI, MCP)
- Queue autoscaling from backlog depth (min/max workers, every minute)
- Dashboard application/environment/preview pages (variables, scaling/scheduler, app moves), resource detail/edit/delete pages (database extensions, cache, queue), organizations with member management, quota editing, and dashboard login, audit log (filters), backups (download + restore + delete), deployment logs (view + download), deploy/restart/rollback/cancel/clone/delete/protection, and retry
- Organization audit webhook subscriptions: `audit_subscriptions` rows with a
  comma-separated action filter (`*`, exact actions, or `prefix.*`), optional
  HMAC-SHA256 secret, an active flag, and a `last_audit_id` cursor seeded with
  the newest event; the five-minute `audit_subscriptions` task resolves each
  subject (organization, application, environment/preview, Database/Cache/
  Queue CR, bucket, deployment, host) to its organization, posts batches of up
  to 500 matching events as `audit.events`, signs with `X-Stratus-Signature`,
  retries failed batches without moving the cursor, and audits deliveries/
  failures; API/CLI/MCP CRUD plus delivery history, test, and on-demand
  dispatch, dashboard section on the organization page with pause/resume, recent deliveries,
  and run-now on `/schedules`
- Audit log CSV export with the same filters as the JSON list
- HTTP Basic auth protection per environment, enforced by the gateway
- Environment variable `.env` import/export
- Users with dashboard passwords, organization memberships (owner/admin/manager/developer/member/finance/restricted/viewer), user-bound API tokens, role enforcement, and membership-scoped dashboard views
- Point-in-time recovery: per-database WAL PVC, WAL archiving, nightly `pg_basebackup`, and restore-to-time Jobs (60s minimum age)
- Idle database/cache sleep with wake-on-connect (`sleepAfterSeconds`; operator-owned wake proxy, direct Service, and namespaced RBAC)
- Automated per-domain certificates from an internal CA (`stratus-ca`), stored in `stratus-gateway-certificates`, with gateway rollout, auto-issue on domain add, delete cleanup, and daily renewal at 03:45
- Application access lists (`application_members`, viewer/developer/admin) enforced across apps, environments, deploy/rollback/retry, domains, previews, and managed resources; dashboard hides inaccessible apps
- Hourly usage metering (`usage_records`) for compute, scheduler, database storage, cache memory, and queue workers; API/dashboard/CLI/MCP reports and live usage
- Environment access grants (`environment_members`) that elevate over application roles, with dashboard/API/CLI/MCP management
- Zero-downtime environment rollouts: `RollingUpdate` (maxUnavailable 0, maxSurge 1, minReady 5s, 300s deadline), rollout status in the CR, deploy waits for the new ReplicaSet, and a dashboard rollout line
- Database/cache/queue grants (`resource_grants`) that elevate over application roles, with dashboard/API/CLI/MCP management
- Rolling 30-day usage quotas (`max_compute_seconds`, database/cache/queue meter caps) enforced on deploy/create and shown in the organization overview/dashboard
- Persistent caches: per-cache PVC plus Valkey AOF (`appendonly yes`, `dir /data`, `Recreate`) so pause/sleep/resume keep data
- Backup verification drills: scratch-database restore Job, table count, cleanup, audit; API/dashboard/CLI/MCP; daily `backups:verify` at 04:00
- Backup failure alerts: `POST /backups/alert`, CLI, and MCP email the organization when the latest backup failed or is older than `STRATUS_BACKUP_STALE_HOURS` (48); daily `backups:alert` at 04:15
- Queue pause/resume: `spec.paused` scales the worker Deployment to 0, the autoscaler skips paused queues, and resume restores `desiredWorkers` to `minWorkers`; API/dashboard/CLI/MCP
- Queue worker bounds: `minWorkers`/`maxWorkers` are settable on create and update (clamped on create) and the autoscaler stays inside them; dashboard, API, CLI, MCP
- Queue backlog history: `queue_depth_samples` records every queue's Valkey depth every five minutes (7-day retention), with a 24h sparkline on the queue page; API/CLI/MCP history and an on-demand sampler
- Cache key browser: `GET /caches/{cache}/keys?pattern=*&limit=50` scans keys with type/TTL and `DELETE` removes one; dashboard table/search/delete, CLI, MCP
- Configurable usage alerts: `organizations.usage_alert_threshold` (0-100, default 80) drives the webhook/email alert pass, `POST /usage/alerts` triggers it on demand with audit; dashboard/API/CLI/MCP
- Deployment-history retention: `deployments:prune` (daily 03:15) deletes terminal deployments older than `STRATUS_DEPLOYMENT_RETENTION_DAYS` (30) while keeping each environment's newest success; `POST /deployments/prune`, CLI, MCP
- Database table browser: `GET /databases/{database}/tables` runs `pg_stat_user_tables` for row counts and total sizes (largest first, 50) and renders on the database page; CLI, MCP
- Notification delivery retry: deliveries now store their payload; `POST /notification-deliveries/{id}/retry` re-sends it and records a new delivery row; the application page lists the 20 latest deliveries with Retry buttons; CLI, MCP
- Bucket object preview: `GET /buckets/{bucket}/objects/preview` returns UTF-8 text up to 64 KiB (415 otherwise), with a dashboard "View" link, CLI, and MCP
- Cache value preview: `GET /caches/{cache}/keys/value?key=` returns type, TTL, existence, and a 16 KiB value preview (string/hash/list/set/zset); dashboard View/Close panel, CLI, MCP
- Database activity: `GET /databases/{database}/activity` lists non-idle `pg_stat_activity` rows (client, state, wait event, duration, query) for writers, with a dashboard "Active queries" table; CLI, MCP
- Per-environment security headers: gateway applies nosniff/frame/referrer/permissions/HSTS from a target flag (`spec.securityHeaders`, default true); cached responses are filtered and re-decorated per target; dashboard/API/CLI/MCP toggle
- Environment IP allowlist: `spec.allowedCidrs` rejects non-matching client IPs with 403 before maintenance/auth; IPv4/IPv6 CIDR matching; dashboard textarea, API, CLI, MCP
- Per-environment rate limits: `spec.rateLimitPerSecond`/`rateLimitBurst` add a per-host token bucket after the global limiter; 429 with `retry-after`; dashboard, API, CLI, MCP
- Installed extensions browser: `GET /databases/{database}/extensions` lists `pg_extension` name/version next to the requested-extension form; CLI, MCP
- Queue backlog purge: `POST /queues/{queue}/purge` (confirm required) returns the pending count and deletes the Valkey list; dashboard button, CLI `queue-purge --confirm`, MCP `purge_queue`
- Bucket object copy/move: `POST /buckets/{bucket}/objects/copy` reads + rewrites the object with a type chosen from the destination extension, optionally deletes the source, and audits it; dashboard form, CLI, MCP
- Environment uptime: `environment_health_samples` records readiness every five minutes (7-day retention); `GET /environments/{env}/health-history` returns samples and uptime %, shown on the environment page; CLI, MCP, on-demand sampler; three consecutive unready samples alert the owning application (webhook/email, signed, 1h dedupe, audited), recovery sends `environment.healthy`/`environment.recovered`, and paused or scale-to-zero environments are skipped
- Notification test: `POST /applications/{app}/notifications/test` sends the configured webhook event and email, records the delivery, and audits it; dashboard button, CLI, MCP
- Self-service password change: `/profile` verifies the current bcrypt password, confirms the new one, updates the user, and audits `user.password_changed`; password reset by email stores only a token hash for 60 minutes, throttles resends for a minute, sends `PasswordResetMail`, confirms the new password, deletes every reset token for the email, and audits `user.password_reset` (login page link + success banner)
- Cache stat history: `cache_stat_samples` records memory bytes, keys, and clients every five minutes (7-day retention); `GET /caches/{cache}/history` powers a 24h key sparkline; CLI, MCP, on-demand sampler; three samples at or above 90% of `sizeMb` trigger a 50% auto-upsize (max 8 GB) from the five-minute task or `POST /caches/{cache}/auto-upsize`, audited as `cache.upsized`
- Per-environment HTTPS redirect: `spec.forceHttps` returns 308 with an `https://host/path` Location for plain HTTP (honors `X-Forwarded-Proto: https`); dashboard, API, CLI, MCP
- Database maintenance: `POST /databases/{db}/maintenance` runs VACUUM (ANALYZE) or ANALYZE, optionally on a validated table name, audits it, and is exposed on the database page; CLI, MCP
- Bucket prefix delete: `POST /buckets/{bucket}/objects/delete-prefix` requires a non-empty prefix and confirm, deletes up to 5 pages of 500 objects, returns the count, and audits it; dashboard form, CLI, MCP
- Deployment comparison: `GET /deployments/compare?from=&to=` returns both deployment summaries and image/digest/commit/environment equality flags; CLI `deploy-compare`, MCP `compare_deployments`
- Read-replica promotion: `POST /databases/{db}/promote-replica` with a replica index and confirm; the operator stops the old primary, clears the standby signal, continues its WAL archive, and repoints the `<name>` Service; CLI `database-promote-replica`, MCP `promote_database_replica`. The primary Service selector now targets `stratus.dev/component=database`, so reads/writes never hit replicas
- Failed queue jobs: `GET /environments/{env}/failed-jobs` reads the tenant `failed_jobs` table through `psql` in the database pod (works with Laravel Rust's `job_id`/`error` and Laravel PHP's `uuid`/`exception`); `POST .../{job}/retry` pushes the payload onto `queues:{queue}` in the environment's Valkey and forgets the row; `POST .../{job}/forget` requires confirm. Dashboard environment page, CLI `failed-jobs`/`failed-job-retry`/`failed-job-forget`, MCP `list_failed_jobs`/`retry_failed_job`/`forget_failed_job`
- Database slow queries: primary Deployments preload `pg_stat_statements`; `GET /databases/{db}/slow-queries` creates the extension if needed and returns the top statements by total execution time; dashboard database page, CLI `database-slow-queries`, MCP `database_slow_queries`
- Cache pattern delete: `POST /caches/{cache}/keys/delete-pattern` requires confirm and a pattern other than `*`, scans and deletes up to 1,000 keys, and reports whether more remain; dashboard cache page, CLI `cache-delete-pattern`, MCP `delete_cache_pattern`
- Backup clone: `POST /databases/{db}/backups/{backup}/clone` validates the name, applies quotas, creates a new Database CR with the source engine/version/storage/extensions, and starts a restore Job that waits for `pg_isready` before applying the dump; dashboard backups page, CLI `database-clone-backup`, MCP `clone_database_from_backup`. Backup handlers now enforce database view/write grants (index, store, cleanup, schedule, verify, download, restore, destroy)
- Deployment comparison UI: the environment Deployments page has From/To selects that open `/environments/{env}/deployments/compare`, rendering image/digest/commit rows with same/changed flags; the handler rejects deployments from another environment with 404
- Domain certificate status: the environment Domains list shows each certificate's issuer, days remaining, and `ok`/`due`/`expired`/`missing` state; issuance persists `<host>.issuer` for both local-CA and cert-manager certificates, domain deletion removes it, and a daily certificate-expiry alert emails/webhooks the owning application at or below `STRATUS_CERT_ALERT_DAYS` (14) with 24h dedupe
- Notification delivery filters: `GET /applications/{app}/notifications` accepts `status`, `event`, and `days` alongside `limit`/`offset` and returns `x-total-count`; `/applications/{app}/notifications` is a paginated dashboard page with the same filters and retry; CLI `notifications --status --event --days`, MCP args on `list_notification_deliveries`
- Application export: `GET /applications/{app}/export` returns a versioned JSON manifest of the application config, environment specs/domains, preview metadata, and Database/Cache/Queue/Bucket metadata; credential-like env keys and URL userinfo are redacted unless `include_secrets=true`. Dashboard link/attachment, CLI `app-export`, MCP `export_application`
- Scheduled S3 exports: daily at 05:00 (`exports_uploaded_scheduled`) uploads `exports/usage/<date>.csv` and `exports/audit/<date>.csv` to the Bucket CR named by `STRATUS_EXPORT_BUCKET`; `exports:run --days 30 --bucket <name>` does it on demand and audits `exports.uploaded`
- Database query termination: activity rows include the backend PID; `POST /databases/{db}/activity/{pid}/terminate` requires confirm and only terminates a backend in that database, auditing `database.query_terminated`; dashboard active-queries table, CLI `database-terminate`, MCP `terminate_database_query`
- Failed-job purge: `POST /environments/{env}/failed-jobs/purge` deletes the oldest N (default 50) with confirm without retrying and audits `environment.failed_jobs_purged`; environment page form, CLI `failed-jobs-purge`, MCP `purge_failed_jobs`
- Slow-query reset: `POST /databases/{db}/slow-queries/reset` (write + confirm) calls `pg_stat_statements_reset()` and audits it; database page button, CLI `database-slow-queries-reset`, MCP `reset_database_slow_queries`
- Bucket object copy/move: bucket page form over the existing copy handler (from/to/move-source)
- Notification CSV export: `GET /applications/{app}/notifications/export` applies the delivery filters and returns a CSV attachment; dashboard Export CSV link
- Route TLS removal: `DELETE /routes/{host}/certificate` (write) drops the host certificate and rolls the gateway without deleting the route/domain; dashboard Remove TLS button, CLI `routes-remove-tls`, MCP `remove_route_certificate`
- Route pagination: `GET /routes?page=&per_page=` returns `total/page/per_page/pages` (invalid values fall back to 1/50); dashboard Previous/Next keeps filters, CLI `--page/--per-page`, MCP `list_routes` fields
- Metric retention: `POST /metrics/prune` (admin, dry-run default) deletes route/queue/cache/health samples older than 1-365 days and audits `metrics.samples_pruned`; CLI `metrics-prune [--confirm]`, MCP `prune_metric_samples`, and the schedules page Prune samples form
- Gateway compression: `CompressionLayer` gzips responses when `Accept-Encoding: gzip` is sent (verified 2079 → 760 bytes on staging HTML)
- Route traffic: gateway exposes `stratus_gateway_host_requests_total`/`_last_request_seconds`; the control plane reads them via the service proxy and adds `requests`/`last_request_at`/`wake_ms`/`errors_5xx` to routes (dashboard Traffic column with wake time, 5xx count, and 24h sparkline; CLI REQUESTS/5XX/WAKE). The `route_traffic` task samples every five minutes into `route_traffic_samples` (7-day retention); `POST /routes/sample` samples on demand, CLI `routes-sample`, MCP `sample_route_traffic`; `GET /routes/traffic/export?hours=&host=` returns a CSV attachment (visible hosts only), dashboard link, CLI `routes-traffic-export`, MCP `export_route_traffic`; `GET /routes/wakes?hours=` lists non-null wake samples, route page Recent wakes, CLI `routes-wakes`, MCP `list_route_wakes`. Live clusters need the gateway metrics container/service port patched once.
- Deployment log search: `GET /deployments/{id}/logs/search?q=&limit=&context=` returns numbered matches, match/total line counts, a truncation flag, and merged context groups; deployment log page search form with context, CLI `deployment-logs --grep --context`, MCP `search_deployment_logs`
- Database parameters: `GET /databases/{db}/parameters` lists ten allowlisted settings; `PUT /databases/{db}/parameters/{name}` validates and applies `ALTER SYSTEM` + reload, audits `database.parameter_set`; `GET /databases/{db}/parameters/history` lists recent changes; database page per-row forms plus recent changes, CLI `database-parameters`/`database-parameter-set`/`database-parameter-history`, MCP `database_parameters`/`set_database_parameter`/`database_parameter_history`
- Route alerts: applications can set `traffic_alert_5xx`/`wake_alert_ms` (settings form, CLI `app-update`), falling back to `STRATUS_ROUTE_5XX_ALERT`/`STRATUS_ROUTE_WAKE_ALERT_MS` (0=off); the `route_alerts` schedule which posts `route.errors`/`route.wake_slow` to the owning application's notification URL/email; `route_alert_states` dedupes per host+kind for 1h unless escalated; `POST /routes/alerts` runs now (CLI `routes-alerts`, MCP `send_route_alerts`); `GET /routes/alerts/history` lists recent sent, failed, and cleared entries with the deleted count (route page Recent route alerts & clears, CLI `routes-alerts-history`, MCP `list_route_alerts`); `POST /applications/{app}/route-alerts/test` sends a sample alert (settings button, CLI `app-route-alert-test`, MCP `test_route_alert`)
- Presigned downloads: `GET /buckets/{bucket}/objects/presign?key=&expires=` returns a SigV4 URL (AWS vector-tested, default 900s/max 7d); object-row Link redirects, CLI `bucket-presign`, MCP `presign_bucket_object`; `GET /buckets/{bucket}/objects/presign-upload` signs a PUT, optionally bound to a normalized `content_type` so the signature covers `content-type;host` and only that type uploads (dashboard Presigned upload form, CLI `bucket-presign-upload --content-type`, MCP `presign_bucket_upload` `content_type`)
- Global search: `GET /search?q=` (dashboard `/search`, home search box) finds applications, environments, Database/Cache/Queue names, buckets, and domains filtered by access (max 20 per group), highlights every match in the dashboard results, and `/` opens it; CLI `search`, MCP `search_resources`
- Queue scale hint: `GET /queues/{queue}/scale-hint` returns depth, 24h average/peak, min/max/current/suggested workers, drain_per_minute/eta_minutes from the last hour, and `scale_up`/`scale_down`/`steady`/`paused`; queue page line, CLI `queue-scale-hint`, MCP `queue_scale_hint`
- Variable diff: `GET /environments/{env}/variables/diff?with=` returns only-left/only-right/changed entries, same_count, and differences; dashboard Compare page, CLI `env-vars-diff`, MCP `diff_env_vars`
- Application import: `POST /applications/import` validates the export manifest, applies quotas, creates the app from its config, recreates Database/Cache/Queue CRs under the prefix, rewrites env resource links and URL hosts, and recreates environments paused with prefixed slugs/hosts and redacted env keys removed, and imports free custom domains as pending rows added to the environment hosts (conflicts are reported), and recreates buckets when the manifest carries credentials (an export with `include_secrets=true`); app deletion now removes bucket rows and credential Secrets. `POST /applications/import/preview` dry-runs the plan and reports every app/env/resource/bucket collision without writing; environments named in the manifest's `previews` array are skipped and reported as `skipped_previews`. CLI `app-import` (`--dry-run`), MCP `import_application` (`dry_run`); the dashboard `/applications/import` page previews the plan and conflicts before confirming and can download the plan as `import-plan.json`
- Bucket update/rotation: `PATCH /buckets/{bucket}` updates endpoint/region/bucket name/path style and rotates credentials as a pair, rewriting the `<name>-env` Secret; bucket page form, CLI `bucket-update`, MCP `update_bucket`. Import now also creates credential-less buckets (counted as `pending_bucket_credentials`) so keys can be added later with the same update path
- Domain DNS verification: the environment Domains list has a Verify DNS button posting to `/domains/{hostname}/verify`, which sets `verified`/`pending` from a resolver check and returns to the environment
- Per-organization usage exports: organizations have an optional `export_bucket` (settings form/API); the 05:00 task uploads each org's usage report to `exports/organizations/<slug>/usage/<date>.csv` and audits `exports.organization_uploaded`, alongside the platform bucket usage/audit export; the organization page lists the latest five uploads from the audit log
- Bucket credential health: the resources page flags buckets whose `<name>-env` Secret is missing or incomplete, and the bucket page shows a warning until keys are set
- Bulk failed-job retry: `POST /environments/{env}/failed-jobs/retry-all` retries the oldest N (default 50) with confirm and returns retried/failed/errors; environment page form, CLI `failed-jobs-retry-all`, MCP `retry_all_failed_jobs`
- Gateway route table: `GET /routes` (API) and `/routes` (dashboard) list every host with application, environment, paused/scale-to-zero state, ready replicas, TLS state/issuer/days, and custom-domain status, a per-host Issue/Renew TLS action (`POST /routes/{host}/issue`, write-checked against the serving application), and application/state/TLS filters; CLI `routes`/`routes-issue`, MCP `list_routes`/`issue_route_certificate`
- Scheduled task history: every scheduled callback records status/timestamps/error in `scheduled_task_runs` (7-day retention); `/schedules` and `GET /scheduled-runs` show the latest run for all 16 tasks, `POST /scheduled-runs/{task}/run` (platform admin + confirm) runs a whitelisted task now, and `GET /scheduled-runs/retention-preview?days=` / `/schedules?preview_days=` dry-runs audit, deployment, preview, and metric retention with would-delete counts (kept latest successes split out); page Run-now + Preview retention forms, CLI `schedules`/`schedules-run`/`schedules-retention-preview`, MCP `list_scheduled_runs`/`run_scheduled_task`/`preview_retention`
- Authorization fixes: deployment page/JSON/logs/download/compare/releases/cancel and dashboard environment metrics/deployments require environment view/write; `GET /api/buckets/{name}` requires app view; application creation requires organization membership; user/API-token management requires a platform admin (dashboard users need Owner/Admin in an org; API tokens keep operator access); database PITR restore and extensions require database write; organization update/quota changes require org Admin, `/audit` requires a platform admin, and the organizations API is membership-filtered
- Fixed queue creation omitting `alertDepth` (null was rejected by the CRD) and purge reporting the Valkey key count instead of pending jobs
- Queue backlog alerts: `spec.alertDepth` triggers a per-queue webhook/email when Valkey depth reaches it, deduped for 24h via `queue_alert_states`; `POST /queues/alerts`, CLI, MCP, dashboard field, every-five-minute check; `GET /queues/alerts/states` lists windows and admin DELETEs clear one or all with audit, shown on the queue page as the last alert plus a Clear action
- Usage forecasts: every usage total now carries `daily_average` and a linear `monthly_forecast`; the dashboard totals table and CSV expose both
- Scheduler run-now: `POST /environments/{environment}/scheduler/run` runs `spec.schedulerCommand` (default `./app schedule:run`) as a one-shot Job through the command runner; API/dashboard/CLI/MCP, visible in the environment commands list
- One-shot deploy commands (`spec.deployCommand`): Job with the new image/env/secrets before rollout, audit log, failure stops before traffic; dashboard/API/CLI/MCP
- cert-manager bridge: apply `Certificate` CRs and mirror the issued Secret into the gateway when `STRATUS_CERT_MANAGER_ISSUER` is set
- Automatic rollback: readiness checks require the expected image; a failed rollout restores the previous succeeded image, waits for readiness, and records the rollback in the failure reason
- External S3 buckets (`buckets` table + `<name>-env` Secret) with env injection; API/dashboard/CLI/MCP
- PgBouncer pooling per database (`poolSize`): sidecar on 6432, `DATABASE_POOL_URL`, transaction mode/scram; pooled databases stay awake
- Log tailing with `grep` and `since_seconds` in the API, CLI, MCP, and a dashboard logs page
- Usage CSV export (`/api/usage/export`, dashboard link, CLI `usage-export`, MCP `export_usage`)
- Kubernetes events timeline per environment (API, dashboard page, CLI, MCP)
- UTC awake windows (`awakeStartUtc`/`awakeEndUtc`) that scale past off-hours to zero
- Dashboard user management (create/list/set password/delete)
- Usage threshold webhooks (`notification_url`, ≥80%, 24h dedupe, audit events)
- Audit date-range filter (`days`) across API, CSV export, dashboard, CLI, and MCP
- Dashboard API token management (create with one-time secret, rotate, revoke)
- Environment linked-resource editor (updates `spec.resources`)
- Application settings editor (repository, branch, notifications URL)
- MCP `stratus://usage`, `usage/current`, `organizations`, `.../buckets`, and per-environment events/log resources plus `inspect_usage` prompt
- Filtered audit CSV download from the dashboard audit page
- Authenticated `/api/health` database probe
- Database read replicas (`readReplicas` 0–5): per-replica PVC/Deployment cloned
  with `pg_basebackup -R`, `<name>-replica` Service, `DATABASE_REPLICA_URL` env
  injection, and `readReplicasReady` status (API/dashboard/CLI/MCP)
- Environment instance sizing (`cpuRequest`/`cpuLimit`/`memoryRequest`/
  `memoryLimit`): operator sets app and scheduler container resources, with a
  dashboard form, CLI flags, MCP fields, and quantity validation (422)
- Scheduled replica scaling: `scheduledReplicas` plus daily UTC
  `scheduleStartUtc`/`scheduleEndUtc` on the Environment CR; the operator uses
  the scheduled count inside the window (overnight windows included) and the
  base `replicas` outside, requeues every minute, and leaves CPU autoscaling
  in charge when enabled; API/dashboard/CLI `--scheduled-replicas`/MCP, 0 clears
- One active deployment per environment: pre-check plus a PostgreSQL partial
  unique index (`409` on overlap); `maintenance:recover-deployments` cancels
  deployments abandoned for 30 minutes and runs every five minutes; the unused
  `POST /deployments` stub was removed
- Email invitations: admin-created one-time links (`/invitations/{token}`,
  7-day expiry, token hash only), public accept page that creates the user and
  membership and signs them in, dashboard invite/revoke UI, API/CLI/MCP
- One-off environment commands: `POST /environments/{slug}/commands` runs a
  shell command as a Job with the environment image, variables, secrets, and
  linked-resource secrets; list, logs, delete, dashboard form/log page,
  CLI (`env-run`/`env-commands`), and MCP tools (1h TTL cleanup)
- Cache operations: `GET /caches/{name}/stats` (memory, keys, clients,
  commands, hits/misses, uptime) and `POST /caches/{name}/flush`, executed with
  `valkey-cli` in the cache pod; dashboard/CLI/MCP
- Database stats: `GET /databases/{name}/stats` (size, connections, active,
  tables, cache-hit ratio, uptime, replicas, and replica lag) through `psql` in
  the pod; dashboard/CLI/MCP
- Application build config: `root_directory`, `framework`, and newline-separated
  `build_commands` on the application; deploy plans use them over the platform
  default, and the build-plan endpoint shows the rendered Dockerfile
- Gateway metrics: `/metrics` on `GATEWAY_METRICS_ADDR` (:9090 in the chart)
  with request/status, cache-hit, canary, maintenance, paused, rate-limit,
  upstream-error, WebSocket, wake counters, and a route gauge
- S3 bucket object browser: SigV4 client (list/get/put/delete) against the
  attached endpoint and credentials Secret, with a dashboard page (including
  downloads and a file picker), API, CLI, and MCP tools; raw binary uploads are
  limited to 25 MB; listings support `limit`/`continuation_token` and return
  `next_token`
- Backup uploads: `POST /databases/{db}/backups/{backup}/upload` reads the dump
  through the existing reader pod and PUTs `backups/<db>/<backup>.sql` to an
  attached bucket; refuses unfinished/failed backups; dashboard form, CLI, MCP
- Live log streaming: `GET /environments/{slug}/logs/stream` follows a running
  pod through the Kubernetes API (`log_stream` + compat) as a plain-text
  response; the logs page has a Stream live/Stop button that appends chunks
- Maintenance mode: `maintenance`/`maintenanceMessage` on the Environment CR;
  the gateway answers every request for that host with a 503 HTML page and
  `retry-after`, bypassing the app; dashboard/API/CLI/MCP control it
- Post-deploy commands: `postDeployCommand` runs as a Job with the new image,
  env, and secrets after health checks; failures record `post_deploy_failed`
  without rolling traffic back; dashboard/API/CLI/MCP
- Environment pause/resume: `paused` scales the Deployment to zero, suspends
  the scheduler, removes HPA/canary, and makes the gateway answer 503 with a
  paused page; deploys return 409 while paused; dashboard/API/CLI/MCP
- Database users: `POST /databases/{db}/users` creates read-only/read-write
  roles by running `psql` inside the database pod and stores credentials in
  `<db>-user-<name>` Secrets (list/drop, dashboard/API/CLI/MCP)
- Deploy lock: `deployLocked` makes deploy/rollback/retry/canary-promote return
  **409** with a clear message; dashboard button and API/CLI/MCP toggles
- Deployment approvals: `requireApproval` holds a deploy as `queued` with
  `approved_at` null (image stored), emails `notifications_email` that it needs
  approval, shows await/approve/reject on the deployments page, and releases
  the existing row through the same job
- Database/cache restart: `POST /databases/{name}/restart` and
  `/caches/{name}/restart` delete the pods and let the Deployment recreate
  them; dashboard/CLI/MCP
- Invitation resend: `POST /organizations/{org}/invitations/{id}/resend`
  regenerates the token/expiry (old link becomes invalid) and redirects the
  dashboard back to the one-time link banner; CLI/MCP
- Invitation email: a rendered `InvitationMail` (subject, HTML, text) is sent
  through Laravel mail on create/resend; the default `log` mailer writes it,
  and `MAIL_MAILER=resend` + `RESEND_API_KEY` delivers it in production
- Deployment email: optional `notifications_email` on the application; the
  deploy job sends `DeploymentMail` on succeeded/failed/cancelled/rolled-back
  after the webhook, through the same mailer
- Usage alert email: optional `notification_email` on the organization; the
  hourly alert pass (and `usage:alerts`) sends `UsageAlertMail` with the
  over-80% rows, alongside the webhook
- Usage digest: `usage:digest` (daily at 09:00) emails a 30-day usage table to
  organizations with `notification_email`; `POST /usage/digest`, CLI, and MCP
  can trigger it on demand
- Audit filters: the dashboard now exposes `subject_type`/`subject_id` (the API
  already did), and the CSV link carries them
- MCP `stratus://environments/{slug}/deployments|releases` (20 latest) and
  `stratus://applications/{slug}/databases|caches|queues|members` resources, joining
  the events/logs/usage/organization/bucket resources
- Safe environment clone: resets `paused`, `deployLocked`, `maintenance`
  (+message), and canary fields instead of inheriting them; optional
  `copy_secrets` copies `<source>-secrets` to the clone (dashboard/API/CLI/MCP)
- Canary deployments: `canaryImage`/`canaryReplicas`/`canaryWeight` on the
  Environment CR, operator-managed `<env>-canary` Deployment/Service, gateway
  routing for `x-stratus-canary: 1` (or the `stratus-canary=1` cookie) plus a
  weighted percentage split, an `x-stratus-canary: true` response header, and
  start/show/promote/abort in the dashboard, API, CLI, and MCP
- CPU-based horizontal autoscaling per environment (operator-managed HPA)
- Resource list pagination (`limit`/`offset`) for databases, caches, queues
- Environment status (Deployment and linked-resource readiness), queue updates
  (replicas, queue, command, FIFO, keep-awake)
- Preview pruning (TTL dry-run/apply), preview updates, deployment retry,
  filtered audit queries, per-database backup retention and cleanup, cache updates
- Scoped API tokens, token expiry, deployment notification webhooks, cross-database restores
- Configurable readiness path/delay/period, scheduled database backup CronJobs
- Database extensions applied by an operator Job; list pagination; audit pruning
- Preview database branches (`database_branch`), organization CRUD, application/org overview
- Moving applications between organizations, preview lifecycle notifications
- Audit events record the token name/dashboard, deployment build logs, environment pod status
- Application deletion removes previews, derived environments, and preview database branches
- Detail endpoints for databases, caches, and queues
- Organization quotas (apps, environments, databases, caches, queues, previews)
- Backup downloads through a short-lived reader pod; queue depth from Valkey
- Notification delivery log with retries, backup schedule status, environment metrics
- Application delete removes managed resources and notification deliveries; database delete removes backup/restore Jobs
- Scheduled audit retention (`maintenance:prune-audit` at 03:00)
- Gateway security headers, request IDs, per-host/IP rate limiting, response caching, TLS termination, and per-domain SNI certificates (loaded from the control-plane-issued Secret on rollout)
- Scheduled preview cleanup (03:30), preview branch refresh, organization force delete
- Token rotation, domain DNS verification
- Scheduler CronJob toggle
- Audit log, Prometheus metrics, API tokens/auth, password-gated dashboard

**Operator**
- Environment → Deployment + Service, optional scheduler CronJob
- Database/Cache auto-sleep: wake proxy Deployment + Service selector switch, direct Service, shared ServiceAccount/Role, sleep annotation
- Reverb → Deployment + Service (3 replicas)
- Preview → derived Environment
- Database → Secret, PVC, Postgres Deployment, Service
- Cache → Valkey Deployment, Service
- Queue → worker Deployment; linked resource env Secrets
- Env secret injection via optional `envFrom`

**Gateway**
- Environment + Reverb CR routes, HTTP + WebSocket proxy
- Pusher event fan-out across Reverb pods
- Sticky WS routing for presence consistency
- Scale-to-zero wake/idle, active WS connection guard

**CLI**
- auth, status, apps, app-update/app-delete, envs, env-create/update/delete/clone
- previews, preview create/delete, logs, databases/caches/queues, backups,
  restore/delete, releases, deployments, rollback, restart, cancel, domains,
  audit, metrics, ship, deploy

**MCP**
- 213 tools + resources + prompts (organizations, applications, environments, previews,
  deployments, logs, resources, backups, releases, env vars/secrets, status,
  queue/database/cache updates, preview pruning, retry, metrics, audit, audit
  webhook subscriptions, and retention preview)

## Verified highlights

- Siren serves through the gateway (production/staging/PR 7)
- Reverb 3 replicas: publish fan-out + sticky presence
- BuildKit API build → registry → Deployment (smoke context)
- Backup → drop table → restore cycle
- GitLab/GitHub preview create → serve → close
- Scheduler CronJob manual run
- Secrets injected but not returned by the API
- Environment variables list/merge/remove update the CR and roll the Deployment
- Secret values stay write-only; list/remove expose keys only and restart pods
- Environment status and queue updates verified against staging
- Preview pruning kept PR 7 while deleting targeted PRs 900-902
- Preview updates change the Preview and derived Environment CRs
- Database retention cleanup kept 1 of 3 labeled backup Jobs; cache resize updated Valkey args
- Read/write token scopes enforced; token deletion fixed
- Deployment webhook delivered `deployment.succeeded`; cross-database restore copied 2 rows
- Expired tokens return 401; health probe fields land on the Deployment; backup CronJob ran a manual Job
- `vector` extension installed by the operator; pagination slices; audit prune deleted 127 then later events
- Preview branch copied 23 tables into `siren_pr_930` and dropped it on delete
- Organization CRUD and application overview verified through API, CLI, and MCP
- Org overview totals; app moved to a temp org and back; preview create/delete webhooks delivered
- Audit actor `audit-bot` recorded; prebuilt build logs returned; staging pod status listed
- Deleting a temp app cascaded its preview, environment, and `siren_pr_950` branch
- Cache/queue/database detail endpoints returned resources and 404s
- Quotas blocked the second app/environment/database/preview with 409
- Backup download returned the SQL file; queue depth read 3 from Valkey
- Notification deliveries logged 1 delivered attempt and 3 failed attempts
- Backup schedule status and staging metrics summaries verified
- App delete cleared DB/cache/queue CRs and notification deliveries; DB delete cleared backup/restore Jobs
- `schedule:list` shows the 03:00 audit prune; dry run counted 54 events
- Gateway returned security headers/request IDs; 300 parallel requests produced 179 × 429
- Preview cleanup command deleted PR 995; schedule lists audit 03:00 and previews 03:30
- Branch refresh moved PR to `siren_pr_1001_...` and dropped the old DB
- Organization force delete removed its app and cache; no-force returned 409
- Token rotation invalidated the old token (401) and issued a working new one (200)
- Domain verification marked localhost verified and an invalid host pending
- Response cache served a 344 KB Siren asset `miss` then `hit`; HTML and cookied requests bypassed it
- HTTPS in the gateway served Siren (200), cached an asset, and upgraded `wss://` (101); HTTP stayed up
- Pausing a database/cache scaled its Deployment to 0 and kept data; resume returned it to 1 replica
- Queue autoscaler took a 5-worker queue to 1 when idle, 3 with 60 jobs, back to 1 after draining
- Dashboard `/applications/{slug}/resources` rendered the cache list (component props verified)
- Audit export returned `text/csv` with 50 event rows; `action=token.rotated` filtered to that action; CLI wrote the file
- Dashboard `/organizations` listed the Local org, its app count, and unlimited quotas
- Staging `.env` exported 20 vars; an imported quoted value round-tripped and the vars were removed
- Backups page listed a succeeded dump; its download returned 724 bytes of `application/sql`; a page-driven restore reset 2 rows to the dump's 1; DB delete removed the Job
- Deployment log page showed the stored prebuilt-image log line
- Dashboard restart changed the Deployment restartedAt; retry created deployment 63
- Application page listed production/staging/PR 7; two orphaned preview environment rows were deleted
- Dashboard deployed `siren:linux` (deployment 64) and created/deleted PR 1234
- Resource-page pause scaled a cache Deployment to 0 and resume restored 1 ready replica; autoscale returned 302
- Audit page showed 178 events; `action=token.rotated` filtered to rotated-token events
- Dashboard forms created a database, cache, worker, and environment; all were removed
- Environment page protection made the gateway 401/200 and unprotect reopened it; metrics showed 1 ready replica; backups page showed the cron schedule
- Dashboard deployments list showed five releases; dashboard deletes removed a temp environment and application
- Dashboard clone created `staging-copy`; the `.env` UI exported 20 variables and imported `UI_VAR`
- A user logged into the dashboard with email/password; a member got 403 deleting an app while an admin got 302
- Preview page, resource pages, and org member management all verified through the dashboard
- Resource lists paginated through API/CLI/MCP; the environment page listed 20 variables
- PITR restored a 2-row database to a 1-row state at the requested timestamp on both the shared and per-database WAL PVC designs; a recent target returns 422
- SNI served a per-domain certificate for `app.example.test` while the wildcard host kept working
- Backup delete removed its Job; the deployment log downloaded as text/plain
- A scoped member saw only their org's app; other org/app pages returned 403
- Extensions `vector, pgcrypto` installed by the operator; a cache delete returned 302; cancelling a succeeded deployment returned 409
- Single variables add/remove; `move-app` moved orgs; replicas 2 + scheduler created/removed the CronJob and scaled the Deployment
- `sleep-lab` slept to 0 and a psql Job woke it in 17s; `sleep-cache` slept and `valkey-cli ping` woke it in 5s with PONG
- Adding `auto.example.test` auto-issued a certificate and served HTTPS 200; renewal changed the serial; deleting removed the keys and fell back to the wildcard cert
- bob (member) saw `policy-lab` until it had an access list; viewer got 200/403 splits, developer could edit the environment, and removing bob hid the app from the API and dashboard
- Two `usage:collect` runs stayed at 3 buckets; totals were `compute 3600 replica_seconds`; org filtering, unknown-org 404, CLI, MCP, and the dashboard page all matched
- A developer environment grant let bob PATCH an environment while the application overview stayed 403; admin let him manage grants; removing it returned 403
- A staging image rollout served 220/220 **200** responses; rollback served 160/160; the CR and dashboard reported `complete` with one updated/available replica
- A database grant let bob read a DB while the app list stayed 403; viewer could not PATCH, developer could; removing returned 403
- A compute cap of 1 made staging deploy 409 (3,600 seconds used); a database cap of 0 blocked creation; the dashboard quota form set and cleared both
- `persist-cache` kept `persist-key` across idle sleep: set returned OK, replicas went to 0, and the wake read returned `persist-value` in 5s
- `drill-db` backup verified in 4s with 1 table; the scratch DB was dropped and no Jobs/Pods remained; a missing backup returned 503
- `backups:verify --dry-run` listed `sched-drill`; the scheduled command verified it (1 table) in 4s and recorded the audit event
- cert-manager issued `cm.example.test` from a `stratus-ca` ClusterIssuer, the gateway served HTTPS 200, and deleting the domain removed the Certificate/keys
- `siren:missing` stayed unhealthy, then rolled back to `siren:linux` after 180s; staging kept serving 200 and ended `rollout=complete`
- `siren-uploads` produced the seven AWS env keys and was injected into a linked environment (`AWS_BUCKET` visible in the pod); CLI/MCP managed it; delete removed the Secret
- `pool-db` ran postgres+pgbouncer 2/2, exposed 6432, and `select 1` through the pooler returned 1; status became ready and delete cleaned everything
- Staging logs: `grep=Server` matched the startup line, a no-match grep returned empty, `since_seconds` windows filtered correctly, and CLI/MCP/dashboard all matched
- Usage export returned `text/csv` with the siren row and `__total__`; CLI wrote the file and MCP returned the same CSV
- A staging restart produced 20 events (Killing/ScalingReplicaSet/Scheduled/Pulled); dashboard, CLI, and MCP listed them
- An off-hours window scaled staging to 0; `00:00-23:59` returned it to 1; clearing restored the normal count
- Created a dashboard user, logged in, changed the password, logged in again, and deleted it from `/users`
- A local webhook received one `usage.threshold` alert at 180% of the compute cap; a second collect sent 0
- Audit `days=1`/`days=3650` both returned 355 (all events are recent); dashboard/CLI/MCP all matched
- Created/rotated/revoked a token from `/tokens`; old token 401, new 200, revoked 401
- Saved `fake-a, fake-b` on `link-env`; the CR and Deployment `envFrom` both updated
- Saved and cleared application repository/branch/notifications from the app page
- MCP listed/read the usage/current/organization/bucket/events/log resources and exposed the usage prompt
- Audit page CSV link carries action/actor/days; the filtered export returned text/csv
- `/api/health` returned 200 with a database count and 401 without a token
- `replica-lab` replica streamed (`pg_is_in_recovery=t`), replicated a primary
  row, and reported `readReplicasReady: 1`; scaling to 0 and delete cleaned up
- `sizing-lab` applied CPU/memory requests+limits to its Deployment; CLI updates
  preserved other fields; invalid quantities returned 422; delete cleaned up
- Two simultaneous deploys returned 200 + 409; the winner succeeded and staging
  stayed 200; a backdated queued row was cancelled by the recovery command
- Invited `carol@example.test`, accepted her link (302 + membership + session),
  revoked a second invite (204), listed via CLI/MCP, and cleaned up
- `/app/siren --help` ran as a Job to `succeeded`; the API returned logs, the
  dashboard log page rendered them, and the Job was deleted
- RustFS S3: the API listed an empty bucket, uploaded `notes/hello.txt`,
  listed it with size/modified, and deleted it; the dashboard upload and CLI
  and MCP put/delete/list worked; the bucket and container were removed
- A `backup-lab` dump (724 B) uploaded twice to `bucket-lab` without the reader
  pod race (**200** both); the object appeared under `backups/backup-lab/`; a
  failed backup was refused with a clear message; all resources were removed
- `staging-canary` reached 1/1 ready and `canaryReadyReplicas: 1`; the gateway
  routed header/cookie requests to it and added `x-stratus-canary: true`;
  promote set the main image and removed the canary
- A bucket object uploaded to RustFS downloaded identically through the API,
  dashboard session, CLI (`bucket-object-get`), and MCP; then cleaned up
- The log stream stayed open past the startup line; a line written to the pod's
  stdout appeared in the stream within seconds
- Enabling maintenance on staging returned 503 with the custom message from the
  gateway while the API stayed 200; disabling restored 200; CLI/MCP matched
- A post-deploy `echo post-deploy-ok` Job completed after a staging deploy; an
  `exit 7` hook recorded `post_deploy_failed` while staging stayed 200
- Pausing staging scaled it to 0, served the gateway 503 paused page, and
  returned 409 on deploy; resuming through MCP restored 1 ready pod and 200
- `users-lab` reader could `SELECT` but not `INSERT`; writer could insert;
  list/dashboard/CLI/MCP matched; dropping users revoked grants and secrets
- Locking staging returned **409** on deploy; MCP unlock allowed the deploy,
  which reached `succeeded` with staging still **200**
- Cloning a paused+locked staging with `copy_secrets` produced a ready clone
  with those flags reset and the marker secret copied; cleanup restored staging
- 2 KB and 1 KB random files uploaded through the raw API and CLI and compared
  byte-for-byte after download; buckets and the container were removed
- Five objects listed in three pages of 2/2/1 with `limit=2` and the returned
  continuation tokens; pagination cleaned up with the bucket
- `/metrics` reported request/status counters and the route gauge; a 503
  maintenance request incremented the maintenance counter
- A 100% canary weight routed ordinary requests to the canary with the marker
  header; weight 0 sent only forced header requests; abort removed it
- `cache-lab` stats reported memory/keys; flush removed the seeded key and
  stats/dashboard/CLI/MCP matched; the cache was deleted
- `stats-lab` reported a 7.8 MB size, 1 connection, 1 table, ~93% cache hit,
  and 0 replicas through the API, dashboard, CLI, and MCP; it was deleted
- `lag-lab` with one read replica reported `replicas=1` and 0 bytes of lag
- Set two build commands on Siren; the build plan's Dockerfile contained them;
  clearing the field restored the default plan
- With approval required, a deploy returned `awaiting_approval` and stayed
  queued; approve ran it to `succeeded`; reject cancelled it while staging
  stayed 200
- Restarting `restart-lab` replaced its pod, readiness returned, and uptime
  reset; the database was deleted
- Resending an invitation invalidated the old link (Invalid page) and made the
  new link valid; the invitation was revoked
- The log mailer recorded the invitation email with the correct recipient,
  subject, and one-time link
- A staging deploy with `notifications_email` set logged the deployment email
  to that address with the success subject and image
- A 1-second compute limit plus `notification_email` produced one usage-alert
  email listing compute at 720000% and stamped `usage_alerted_at`
- With approval required, the deploy logged an approver email (subject, link,
  deployment id); approving it ran to `succeeded`
- `usage:digest` logged the digest email with the 30-day compute/database/cache/
  queue table to the organization address
- The CLI `usage-digest` triggered the same email through `/usage/digest`
- `POST /backups/alert` returned `{"sent":1}` for a failed probe backup and the
  log mailer recorded `Backup alert: Local` with the failed database row
- Filtering audit by `environment/staging` returned only those events in the
  API, dashboard, and CSV
- A `rotate-lab` database user `lab_user` was created (underscore secret name
  `rotate-lab-user-lab-user` now valid); rotation changed the `pg_authid`
  SCRAM hash and Secret, the old password failed over scram from a fresh pod
  while the new one returned `1`, CLI and MCP returned matching URLs, and the
  dashboard page rendered **200** with the Rotate action; the database and
  user were deleted with no pods, Secrets, PVCs, or Jobs left.
- An audit webhook dispatched one `member.added` batch (delivered, HTTP 200,
  1 event); after pointing it at a closed port and removing the membership, a
  dispatch returned **502** and the deliveries list showed the failed attempt
  with its connection error, then the retried delivery succeeded; API, CLI,
  MCP (206 tools), and the organization page props all matched.
- With an existing health alert, a ready staging sample sent one
  `environment.healthy` webhook and audited `environment.recovered` (the
  unhealthy pass was deduped); synthetic samples and the URL were removed.
- Pausing an audit webhook from the organization page returned **302** and set
  `active: false`; resuming returned **302** and set it back; both events were
  audited, and the subscription was deleted.
- Two `POST /applications` calls with one key returned the same app id (41); a
  CLI `ship --idempotency-key` created `idem-cli`, an API replay with a
  different slug returned the same id (42), and both apps were deleted with no
  CRs left.
- Queue alert state list showed two synthetic windows; CLI cleared one, MCP
  listed and cleared the rest, the queue page showed the last alert and its
  Clear action returned **302**, and audits recorded both clear kinds. The
  queue and states were removed.
- Two deploys with the same `Idempotency-Key` returned deployment 98 both
  times (second `idempotent_replay: true`) and added exactly one row; CLI and
  MCP replays returned 98, and the test row was deleted with staging still
  **200**.
- Setting staging to 2 scheduled replicas with an all-day UTC window scaled
  its Deployment to 2 within two seconds; CLI and MCP set/cleared it, clearing
  restored 1, the dashboard page rendered the schedule fields, and the CR
  ended with no scheduled values.
- Three synthetic unready staging samples triggered one
  `environment.unhealthy` webhook (3 samples) and audited
  `environment.health_alert`; a second run, CLI, and MCP sent 0 (dedupe), and
  the scheduled run succeeded; the samples and webhook URL were removed.
- A synthetic 5-day certificate for `expiry-lab.siren.local` triggered one
  `certificate.expiring` webhook (4 days remaining, threshold 14), audited
  `certificate.expiry_alert`; a second run sent 0 (24h dedupe), CLI/MCP
  returned 0, and the scheduled run recorded success. The domain row and
  secret keys were removed afterward.
- A signed `notification.test` delivery stored its secret; after clearing the
  application secret, `POST /notification-deliveries/{id}/retry` still sent a
  valid `retrysecret` signature, both delivery rows kept the secret internally,
  and API rows never exposed it; rows/settings were cleaned up.
- A 256 MB `upsize-lab` cache with three samples at 99% returned a dry-run
  decision of 384 MB without changing the spec; the real call set
  `spec.sizeMb=384` and audited `cache.upsized`; CLI/MCP dry runs agreed, and
  `POST /scheduled-runs/cache_auto_upsize/run` raised it to 576 MB after new
  96% samples; the cache, samples, pods, and PVC were removed.
- A notification webhook with secret `appsecret` received `notification.test`
  with an `X-Stratus-Signature` matching a recomputed HMAC and an
  `X-Stratus-Event` header; the application JSON never exposed the secret;
  `app-update --clear-webhook-secret` kept the URL and removed the signature;
  MCP set `mcpsecret` and the next event verified; the dashboard app page
  reported `has_notifications_secret: true`; URL/secret were cleared after.
- Enabling two-step verification on `/profile` set the user flag and audited
  it; the next sign-in returned **302 → /two-factor** and the log mailer
  carried a six-digit code; a wrong code returned to `/two-factor`, the right
  one returned **302 → /** with an authenticated session, and the code row was
  deleted; disabling cleared the flag/codes and audited it, after which the
  password alone signed in. Users and codes were cleaned up.
- Requesting a reset for a throwaway user returned **200** with the same
  "if that email has an account" copy; the log mailer captured a 60-minute
  `reset-password/<token>` link; the page accepted `newpassword456` with a
  **302** to `/login?reset=1`; the new password logged in, the old password
  redirected back, token reuse failed, an invalid token showed the expired
  page, and `user.password_reset` was audited. The user and reset rows were
  deleted afterward.
- The duration CSV for staging returned **200** with the new
  `duration_bucket` column; a synthetic 90-second deployment exported as
  `under_2m`, all 33 existing rows matched their bucket, and the row was
  deleted afterward.
- The import preview page's **Download plan (JSON)** action returned **200** with
  `content-type: application/json` and
  `content-disposition: attachment; filename="import-plan.json"`; the plan had
  a new slug and no conflicts, an invalid manifest returned **422**, and the
  application list stayed `['siren']` (nothing was created).
- Retention preview for 30 days reported 2 audit events, 0 deployments to
  delete (1 kept latest success), 1 preview, and 1 metric sample from
  throwaway backdated rows; every row still existed after the preview, the
  dashboard `/schedules?preview_days=30` rendered the same counts, and the
  rows were deleted afterward (preview returned all zeros again).
- Clearing a fake host and clearing all alert windows returned **200**
  (`deleted: 0`; no live states were removed), appeared in
  `GET /routes/alerts/history` as `route.alert_state_cleared` and
  `route.alert_states_cleared`, rendered as `cleared` / `cleared all` in the
  CLI table, and the live `/routes` page props carried those actions.
- Global search for `siren` returned 2 results and `/search` rendered **200**
  with the highlight bundle; a server-side render of `<Highlight>` marked
  `Sir` inside `Siren` and escaped a `<script>` probe without emitting
  markup.
- A typed presigned PUT for `text/plain; charset=utf-8` returned
  `X-Amz-SignedHeaders=content-type%3Bhost`; an independent Python SigV4
  recomputation matched the signature, the untyped URL signed only `host`,
  different types produced different signatures, and `content_type=nope`
  returned **422**; the CLI `--content-type` and MCP `content_type` matched.
- An audit webhook with `member.*` received `member.added` and
  `member.removed` with a valid HMAC-SHA256 signature; a `deployment.*`
  filter delivered 0 while advancing its cursor; a webhook pointed at a
  closed port returned **502** and kept its cursor, then delivered after the
  URL was restored; paused subscriptions held events until re-enabled;
  invalid action patterns returned **422**
- MCP listed 16 resources including staging deployments and read 20 rows; the
  database/cache/queue/member, release, and organization member/invitation
  resources brought the list to 25
- `echo deploy-command-ok` ran before rollout and was audited; `exit 1` made the deployment `deploy_failed` with no leftover Job; empty/null clears the field
- Resource pages updated DB storage/retention/schedule, cache size/policy, and queue workers; org member add/role/remove worked
- Member token got 403 on member add/org delete/app delete; owner token succeeded; audit actor became the bound user's email
- Autoscaling created `staging-hpa` (1–3 replicas, 65% CPU), then deleted it and restored 1 replica
- Deployment retry and filtered audit verified through API, CLI, and MCP
- Specific-release rollback validates ownership/status and redeploys that image
- API auth 401/200, webhook signature paths bypass bearer auth
- Dashboard redirects guests to `/login`, accepts the password, survives CSRF checks, and logs out

## Working in loops (read this first on resume)

This project advances in short vertical loops. Each loop ships one
user-visible slice, verifies it live on kind, updates docs, and cleans up.

**Start of loop**

1. Read this file.
2. `kubectl get pods`, check `/tmp/stratus-*` processes, `df -h /`.
3. Pick one M1 gap or stub from **Pending tasks**.
4. Free disk before a large build (remove old targets, prune Docker cache).

**During the loop**

- Implement following `AGENTS.md` conventions.
- Match sibling handlers/builders; don't invent a parallel pattern.
- Add or update tests where the slice has unit-testable logic.
- Build the actual binary (`cargo build`), not only `cargo test`.
- Verify against the live cluster: curl, kubectl, CLI, and MCP, token-expiry and token-staleness visibility on the tokens page, and
per-host route activity, deployment approval reminders, and a waiting-time
badge for unapproved deployments, environment health/event CSV exports, and
audit log pagination, wildcard audit filters, slow-query/key CSV exports, and
timeline-to-audit-log links, automatic domain verification, domain lifecycle
audit, org resolution for domain events, verification emails, stalled-domain
alerts, domain check timestamps, OpenAPI coverage for the new exports, and a
route-table CSV, wildcard subject filters, host activity from the CLI/MCP, and
member-list CSVs, a token inventory CSV, a deployment history CSV, and a bucket
list CSV, a certificate inventory CSV, and organization retention overrides in
the retention preview, application and environment inventories, and an
organization list CSV, backup/invitation/run/users/delivery CSVs, OpenAPI for every export, and
redeliveries in delivery history, a queue alert-state CSV, and a full release
hygiene pass.
- Use throwaway CRs/environments and delete them afterward.

**End of loop**

- Update `README.md`, `docs/06`, `docs/07`, this file, OpenAPI, CRD YAML, and
  CLI/MCP READMEs when behavior changed.
- Update test counts.
- Clean up test resources and temp build targets.
- Report: shipped, verification output, counts, disk, next candidate.

**Disk rules**

- Use `CARGO_TARGET_DIR` under the session temp directory and remove it after
  copying the binary to `/tmp`.
- Keep `/tmp/stratus-control-plane`, `/tmp/stratus-operator`, `/tmp/stratus-cli`,
  `/tmp/stratus-mcp`.
- Prune Docker build cache/images when space is tight.
- OrbStack has stopped twice under pressure. Recover with `orb start`, then
  restart port-forwards, operator, and control plane.

**Hard-won gotchas**

- Control plane must run with cwd `apps/control-plane`.
- `cargo test` does not rebuild `bin`; the operator can silently run stale.
- API auth is enabled; use `STRATUS_TOKEN=$(cat /tmp/stratus-token)`.
- Environment CR names are global; duplicate slugs return `409`.
- Reverb pinning: WS connections stick to the lowest endpoint IP; publishes fan
  out to all replicas.
- Before compaction, write pending state here. On resume, read this file before
  touching anything.
- Gateway TLS: Secret `stratus-gateway-tls` (`tls.crt`/`tls.key`) mounted at
  `/tls`, with `GATEWAY_TLS_ADDR=0.0.0.0:8443` and the cert/key paths. Regenerate
  with `openssl req -x509 -newkey rsa:2048 -nodes -keyout tls.key -out tls.crt
  -days 365 -subj '/CN=*.siren.local' -addext
  'subjectAltName=DNS:siren.local,DNS:*.siren.local'`, recreate the Secret, and
  restart the gateway. The Helm chart does this when `gateway.tls.enabled=true`.
- `STRATUS_QUEUE_JOBS_PER_WORKER` (default 20) controls how many backlog items
  one worker should drain in the queue autoscaler.
- Dashboard forms are session-gated web routes using the shared `csrf_token`
  prop; the API keeps bearer-token auth.
- Wake proxy image: build `services/wake-proxy` statically
  (`RUSTFLAGS="-C linker=rust-lld"`, `CC=zigcc`, target
  `aarch64-unknown-linux-musl`), then `FROM scratch` + binary; import into kind
  (`docker save` → `docker cp` → `ctr -n k8s.io images import`). Do **not** add a
  TCP readiness probe on the proxy port: the kubelet probe itself connects every
  few seconds and keeps the workload awake. The proxy has no probe by design.
- Wake proxy RBAC is shared per namespace (`stratus-wake-proxy`
  ServiceAccount/Role/RoleBinding); the operator leaves it in place after the
  last auto-sleep resource is removed.
- Rollouts: the operator requeues every 5 seconds while `status.rollout` is
  `progressing`, so status settles quickly; a ready old pod is not enough for
  the deploy job, which requires `observedGeneration`, updated, and available
  replicas to catch up.
- cert-manager dev setup: install v1.17.1, copy `stratus-ca` to a
  `stratus-ca-tls` Secret in the `cert-manager` namespace (keys `tls.crt`/
  `tls.key`), create a `stratus-ca` ClusterIssuer, then restart the control
  plane with `STRATUS_CERT_MANAGER_ISSUER=stratus-ca`.
- Certificates: the control plane signs with `stratus-ca` and writes
  `stratus-gateway-certificates`, then patches the gateway pod template with a
  `stratus.dev/certificates` nanosecond timestamp. The gateway only reloads
  `/certs` at startup, so every issue/renew restarts the gateway. Re-establish
  the 18443 port-forward after a rollout; a service port-forward can stay bound
  to the terminating pod and serve the old certificate.

## Recent 30-loop run

Added and verified live: environment variables and secret key management,
release history, environment clone, scoped/expiring tokens, deployment
notifications, preview pruning/updates/database branches, database
retention/cleanup/extensions/scheduled backups/cross-database restore, cache and
queue updates, health checks, audit filtering/retention/actors, list pagination,
organizations/overview/app moves, deployment logs/retry, environment status and
pod listings, and resource detail endpoints.

## Third run (loops 46-125)

Point-in-time recovery (per-database WAL PVC, nightly base backups,
restore-to-time with a 60s guard), backup verification drills with a daily
scheduled run, one-shot deploy commands, automatic rollout rollback,
cert-manager issuance, external S3 buckets, PgBouncer pooling, log search,
usage CSV export and alerts, environment events, awake windows, dashboard
users/tokens/settings, audit date filters, linked-resource editing, MCP
usage/current/organization/bucket/events/log resources, filtered audit CSV,
health probe, idle database/cache sleep
with wake-on-connect,
persistent caches
(PVC + AOF), automated per-domain certificates from a local CA, application
access lists with viewer/developer/admin roles, environment and
database/cache/queue grants, hourly usage metering with rolling 30-day quotas,
zero-downtime rollouts, gateway response caching, TLS termination,
per-domain SNI certificates, environment Basic-auth protection, database/cache
pause/resume, queue autoscaling, audit CSV export, `.env` import/export, HPA
autoscaling, users with dashboard login + organization roles plus
membership-scoped views, and a full dashboard: application/environment/preview
pages (variables, scaling/scheduler, app moves), resource detail/edit/delete
pages (database extensions, cache, queue), organizations with members and
quotas, audit log, deployment logs and lists (view/download/cancel), backups
(download/restore/delete), preview create/delete, environment clone, `.env` UI,
metrics, protection, deploy, restart, rollback, retry, and deletes.

## Second run (loops 31-45)

Quotas, backup downloads, queue depth, notification delivery logs, backup
schedule status, environment metrics, cascade cleanup, scheduled audit/preview
maintenance, gateway headers/request IDs/rate limits, preview branch refresh,
organization force delete, token rotation, and domain verification, HMAC-signed notification webhooks with signature-preserving
retries, cache memory auto-upsize, certificate expiry alerts, environment health
alerts (with recovery notifications), daily scheduled replica scaling,
idempotent application, deploy, and managed-resource creation, distinct
create/update audit events for managed resources, 30-day idempotency-key
retention, system-actor attribution for scheduled and deploy work,
per-resource activity timelines on the database/cache/queue pages, and audit
events for database-user credential changes, and downloadable resource activity
CSVs on every resource page, including environments, from the CLI and MCP, and
manual audit-webhook redelivery, application-change audit, a self-service
account activity trail, per-organization audit retention, actor filters on
audit webhooks, an organization-wide activity timeline, inline webhook
editing, API token expiry reminders, and organization activity from the CLI
and MCP, token-expiry and token-staleness visibility on the tokens page, and
per-host route activity, deployment approval reminders, and a waiting-time
badge for unapproved deployments, environment health/event CSV exports, and
audit log pagination, wildcard audit filters, slow-query/key CSV exports, and
timeline-to-audit-log links, automatic domain verification, domain lifecycle
audit, org resolution for domain events, verification emails, stalled-domain
alerts, domain check timestamps, OpenAPI coverage for the new exports, and a
route-table CSV, wildcard subject filters, host activity from the CLI/MCP, and
member-list CSVs, a token inventory CSV, a deployment history CSV, and a bucket
list CSV, a certificate inventory CSV, and organization retention overrides in
the retention preview, application and environment inventories, and an
organization list CSV, backup/invitation/run/users/delivery CSVs, OpenAPI for every export, and
redeliveries in delivery history, a queue alert-state CSV, and a full release
hygiene pass.

This pass stopped after loop 394 at ~590k context (59%), below the 75% guard.
Everything is verified, documented, committed, and pushed; the tree is clean
and the binaries, control plane, and operator are current. The remaining
candidates below are either blocked by the environment or larger than one safe
vertical slice.

## Pending tasks (priority order)

### Blocked by environment

1. **Shared Reverb presence across nodes.** Sticky WS routing keeps presence
   consistent on one pod; true horizontal presence needs shared state in the
   Reverb crate (Redis scaling), not just the gateway.
2. **Publicly trusted ACME issuer.** The cert-manager bridge ships and was
   verified with a local CA ClusterIssuer; a public ACME issuer still needs a
   real domain/DNS.
3. ~~**Multi-node / HA validation.**~~ Done loop 866: 3-node embedded-etcd
   k3s + CNPG 3 instances + operator leader election + failover drills.
4. ~~**GitHub Actions billing.**~~ Resolved in loop 826 by making the
   repository public (Apache-2.0): CI and Images workflows run on the free
   public tier and CI passed on `main`.

### Next loop candidates (post-596)

> Full status-verified inventory and dependency order:
> **`docs/10-feature-gap-inventory.md`**.

> Unattended: `scripts/ralph.sh --for 1h` starts one fresh session per loop
> until the deadline (default 3600 s per iteration; the deadline only gates
> new starts, so a running loop finishes) and stops on a no-commit iteration.
> See `docs/09-session-performance.md` → **Ralph mode**.
>
> **Next candidates (status 2026-12-18):**
>
> 1. ~~**Owner review of UI pass 1**~~ **Done** — owner approved the
>    form-first UI for v0.1 on 2026-12-18 (all 31 remaining pages migrated in
>    loop 847; screenshots in `/tmp/stratus-ui-shots/`; `docs/23` UI gate
>    checked; commits pushed to `main`). No v0.1.0 tag yet.
> 2. ~~**Agent-first fresh-install + end-to-end verification**~~ **Shipped
>    loop 848** — chart-managed `stratus/mcp` Deployment/Service at console
>    ingress `/mcp`, `STRATUS_MCP_URL` + `STRATUS_TRUSTED_HOSTS`, MCP image in
>    Images/Release/release verifier/dry-run/k3s installer/GHCR cleanup,
>    `apps/mcp/Dockerfile`, docs/13 refreshed, live packaged-MCP + agent-token/
>    pin/budget/scope/approval/single-use/attribution probes passed.
>
> Done since: CI provider CVE bump (`553d8c1`), legacy GHCR cleanup, external
> application-registry hardening (loop 844/845), taste extraction and UI pass 1
> (loop 846), chart-managed MCP + agent-first fresh-install acceptance (loop
> 848), Debian runtime image package-upgrade + npm@12.2.3 + documented
> 90-day no-fix/tar exceptions fix, Node 24 minimum / Node 26 default image
> upgrade (2026-12-19), Octane libaom3 exception + 360m multi-arch build
> timeout, native amd64/arm64 runners + GHCR registry build cache
> (2026-12-20), legacy GHCR cleanup follow-up (loop 850, 2026-12-20), and
> Debian trixie base images + exception pruning (loop 851, 2026-12-20).
>
> Remaining items are owner/environment-bound: first real `v0.1.0` tag push
> (owner decision), real-host cold install/acceptance, multi-node/HA
> validation, public ACME/DNS credentials, and shared Reverb presence.
> Follow-ups (optional, not release blockers): npm adopting tar 8.x (drops
> the 22 tar exceptions), Debian fixes for trixie `libxml2`/`linux-libc-dev`,
> and Terraform provider release/listing once tags are approved. Legacy runtime
> and bookworm base GHCR tags are retired; local Zot/launcher use trixie, all
> 6 default pods are Running, and `docs/10` is refreshed to loop 853. Loop 854
> then rehearsed the one-command installer on a fresh Ubuntu 24.04 VM with
> published GHCR digests and fixed the fresh-host bugs it exposed (CNPG
> server-side apply, BuildKit AppArmor, console certificate issuer, gateway
> Service/Traefik edge routing, gateway TLS, installer rollout waits). Remaining
> v0.1 acceptance still needs a real cloud host + domain/DNS/public ACME; a
> fresh loop should exit with `NO_UNBLOCKED_CANDIDATES` only if no candidate
> above is wanted.
>
> **Shipped at loop 845:** authenticated external-registry push/pull deploy
> proof — fixed `registry::ensure_pull_secret` to use `string_data` (no
> double base64) and `deployment` pull-secret names for Environment CR
> `imagePullSecrets: []string` with pod-spec `LocalObjectReference` conversion
> (control plane **382** tests, `fmt` clean). Live: authenticated throwaway
> Zot 5051, stock-laravel fixture, deployment 413 pushed/pulled
> `host.docker.internal:5051/loop845-ext:manual-413`, generated
> `stratus-registry-pull` attached, `/up` + `/fixture` 200 via gateway; cleanup
> removed app/DB/secret/images/Zot/git daemon and restored the original
> launcher; staging HTTP/HTTPS 200, health 401/200, disk ~5.5 GiB `/` / ~4.9
> GiB node. Also repaired missing kind node containerd snapshot dirs
> `6268`–`6271` from content blobs with xattrs/caps and re-imported
> `moby/buildkit:rootless`. Details in `docs/07`.
>
> **Shipped at loop 843:** base-image digest pinning from release manifests —
> runtime-spec `base_image_manifest_key` declarations, fail-closed
> `STRATUS_BASE_IMAGE_MANIFEST` parsing of the five `release.base_images`
> digests, Rust/PHP `FROM ...@sha256:...` pinning with explicit registry
> overrides winning, `base_image` in BuildPlan/OpenAPI/generated Rust client,
> deploy preflight 422 before enqueue; control-plane unit tests + spec/script
> checks; live kind build-plan pins for siren (Rust) and a throwaway PHP app,
> malformed-manifest 422 fail-closed, restored launcher, staging HTTP/HTTPS
> 200, disk ~2.9 GiB free on `/`.
>
> **Shipped at loop 842:** Images `workflow_dispatch` ergonomics —
> `images` selector (`all`, four runtime images, `rust-base`, `php-base`,
> per-tag `php:8.5-fpm`/`php:8.5-octane`/`php:8.6-fpm`/`php:8.6-octane`,
> `chart`) and opt-in `force_all` boolean; empty dispatch diffs `HEAD^..HEAD`
> (fallback all on root commit); unknown selectors fail closed; workflow
> selection logic executed against temporary git repositories in
> `scripts/test-release-publishing.py` (explicit selection, `all`,
> `php-base,rust-base`, `force_all`, invalid selector, default dispatch diff,
> push diff parity, Octane-only detection, root fallback). Docs 38/20/23/18
> updated; `release publishing checks passed`, `vulnerability gate checks
> passed`, `action pins ok: 65 references (11 actions) in 6 files`,
> `legacy GHCR cleanup checks passed`, secret-scan 7 tests OK, 5 workflows
> YAML parsed, `bash -n scripts/ci-local.sh` ok; live stack unchanged (6
> default pods / 18 total, 0 Jobs, 0 CronJobs, apps `[siren]`, API health
> 401/200, staging HTTP/HTTPS 200, Zot `[siren, stratus/php, stratus/rust]`,
> 4 certs, disk ~2.9 GiB free on `/`); no service rebuild/restart and no
> workflow dispatched.
>
> **Shipped at loop 841:** legacy GHCR tag cleanup tooling —
> `scripts/ghcr-legacy-cleanup.py` (dry-run plan, guarded apply, base-image /
> release-tag / `main` / full-SHA protection, all-legacy-only deletion),
> `.github/workflows/ghcr-cleanup.yml` (guarded manual dispatch), and
> `scripts/test-ghcr-cleanup.py` (fake-API pagination/plan/apply/auth/error
> tests + workflow assertions); docs 20/23/38/07/19 updated; verification:
> `legacy GHCR cleanup checks passed`, action pins 65 refs (11 actions) in 6
> files, YAML parsed for 5 workflows, no GHCR deletion run, live stack
> unchanged, disk ~2.9 GiB free on `/`.
>
> **Shipped at loop 840:** dependency and image vulnerability scanning gate —
> `scripts/vulnerability-policy.json` (CRITICAL always; HIGH with a fix;
> exceptions need package/justification/<=90-day expiry),
> `scripts/vuln-gate.py` (fail-closed Trivy JSON policy gate with summary
> output), `scripts/test-vuln-gate.py` (offline policy/gate/report/workflow
> tests), Trivy filesystem scan in CI and pushed-digest scans in Images/Release
> (`aquasecurity/trivy-action@ed142fd0… # v0.36.0`), docs 20/23/38 updated;
> verification: policy ok, gate checks passed, action pins 64 refs (11 actions)
> in 5 files, release publishing checks passed, shell/YAML parsed; no service
> rebuild/restart, live stack unchanged, disk ~2.9 GiB free on `/`.
>
> **Shipped at loop 839:** GitHub Actions SHA pinning — all 58 remote `uses:`
> references across `ci.yml`, `images.yml`, `provider-release.yml`, and
> `release.yml` pinned to full 40-char commit SHAs with version comments (10
> actions); `azure/setup-helm@v5` peeled to its commit and
> `dtolnay/rust-toolchain@1.100` pinned to its branch-head commit.
> `scripts/check-action-pins.py` enforces full lowercase SHAs, comments, and
> cross-workflow consistency in `make ci` and the CI `shell` job;
> `scripts/test-release-publishing.py` carries the pin snapshot plus
> unpinned/short/uncommented/inconsistent fixtures. Update procedure (peel
> annotated tags, update snapshot, run checker/actionlint/CI) documented in
> docs 38/23/20. Verification: all 4 workflows parse, shell/py syntax clean,
> `action pins ok: 58 references (10 actions) in 5 files`,
> `release publishing checks passed`, secret-scan 7 tests OK, `make docs-check`
> 5 tests OK (54 pages/55 links, deterministic). No service rebuild/restart;
> live stack unchanged, disk ~2.9 GiB free on `/`.
>
> **Shipped at loop 838:** verification index refresh — `docs/19` now indexes
> loops 831-837 with current `docs/07` offsets; added the docs-only loop 832
> publishing/release procedure record and retitled loop 831; all rows >= 780
> verified against headings; `make docs-check` passed (5 tests, 54 pages, 55
> links); no source rebuild/restart; disk ~2.9 GiB free on `/`.
>
> **Shipped at loop 837:** release workflow publish gate — `release.yml` runs
> `scripts/verify-release.py dist/release --expect-version --expect-tag
> --expect-commit` after `assemble-release.sh` and before upload +
> `gh release create`; `test-release-publishing.py` asserts the step/order and
> verifies the stubbed assembly directory and tarball; full SSD `make ci`
> passed; docs 38/07 updated.
>
> **Shipped at loop 836:** offline release-artifact verifier
> (`scripts/verify-release.py` + `scripts/test-verify-release.py`, 9 tests)
> validating a downloaded `stratus-X.Y.Z-release.tar.gz` bundle or extracted
> release directory: manifest schema/version/tag/commit, digest-pinned runtime,
> chart, and base-image refs, artifact sizes/SHA-256, CycloneDX SBOM
> spec/components, clean secret-scan metadata, exact `SHA256SUMS` file set,
> and exact bundle members (rejects extra/missing/duplicate/symlink/path
> traversal and renamed bundles). `release-dry-run.sh` now validates through
> it; test wired into `ci-local.sh`/`ci.yml`; docs/38 and docs/07 updated.
> Live `release-dry-run.sh` against local Zot passed for commit `4f31f3c9…`
> (verified release v0.1.0, 6 bundle files, 789 SBOM components, secret scan
> clean over 740 files, Zot catalog restored); no service restart.
>
> **Shipped at loop 835:** full `make ci` with the SSD target passed end to
> end (all checks green, no source drift, live stack unchanged, disk ~2.9 GiB
> free on `/`); details in docs/07 and the loop 835 entry above.
>
> **Shipped at loop 834:** local release drill `make release-dry-run`
> (`scripts/release-dry-run.sh`, `scripts/stub-oci-image.py`,
> `scripts/test-release-dry-run.py`): validates the tag, publishes the chart
> at an explicit `X.Y.Z` version into a throwaway local Zot repo, pushes stub
> runtime/base manifests, signs/attests everything with a throwaway local
> cosign key, runs `assemble-release.sh` (20 verifications), validates
> manifest/SHA256SUMS/bundle, and cleans up. Live verified against local Zot,
> no service restart; details in docs/07 and the loop 834 entry above.
>
> **Shipped at loop 779:** Siren Laravel Rust 0.4 live rollout. Zot's SSD
> registry was rebuilt into a fresh directory (fixing the exFAT/fskit stale
> bind mount that returned 503), BuildKit was started from the kind node's
> cached `moby/buildkit:rootless` image, and `../laravel-rust` commit `fd8ff84`
> was built and deployed to staging as deployment **250**
> (`host.docker.internal:5050/siren:manual-250`, laravel-rust 0.4.0). Staging
> HTTP/HTTPS 200, `/api/version` 0.4.0, 6 pods, 0 Jobs; details in docs/07/19
> and the handoff above. Loop 778 had already upgraded Siren to 0.4.0 through
> its 93 tests; `laravel-rust-reverb` 0.4.0 remains single-process in-memory,
> so ADR-0006 sticky routing is unchanged.
>
> **PHP development enabled (owner decision, 2026-12-16).** The owner removed
> the roadmap gate that deferred the Laravel PHP runtime until a real-host
> Rust install; v0.1 stays Laravel Rust only with its blocked checklist, while
> Laravel PHP is developed now as the v0.3 second runtime from
> `docs/37-laravel-php-runtime-plan.md` (ADR-0011). The other blockers
> (images/registry decision, keyless cosign OIDC, fresh-host install,
> multi-node HA, DNS-01 creds, Actions billing) remain blocked/decision-bound.
>
> **Shipped at loop 780 — Laravel PHP runtime, Phase 0 (runtime abstraction).**
> `packages/runtime-specs/php-laravel.yaml`; `RuntimeKind` +
> `BuildRuntime::LaravelPhp`/PHP Dockerfile seam; application runtime
> validation on create/update/import/export; Laravel detection from
> `composer.json`; build-plan selection; per-runtime doctor dispatch; CLI/MCP/
> OpenAPI/dashboard runtime surfaces. Verified live (probe app created with
> `php-laravel`, PHP build plan served, unknown runtimes 422, probe deleted);
> details in `docs/07` and the loop 780 entry above.
>
> **Shipped at loop 782 — Laravel PHP runtime, Phase 1 (base image matrix).**
> `deploy/images/php/` (PHP 8.5/8.6 FPM, Nginx, Composer 2, Node 22/24 arg,
> Laravel extensions, labels, entrypoint stub), `scripts/build-php-image.sh`,
> `STRATUS_BUILD_BASE_IMAGE_PHP`, workflow `php-base` matrix with SBOM/scan,
> fixture snapshot test; built 8.5, pushed to local Zot, and verified in a kind
> Pod. Details in `docs/07` and the loop 782 entry above.
>
> **Shipped at loop 783 — Laravel PHP runtime, Phase 2 (build plan/Dockerfile).**
> `stratus-domain` PHP Dockerfile with Composer/npm commands, cache mounts,
> temporary non-secret build `.env`, optional BuildKit secrets
> `composer_auth`/`npm_token`, runtime config-cache decision
> (`STRATUS_CONFIG_CACHE=runtime`, `STRATUS_PHP_CONFIG_CACHE=build` opt-in);
> `BuildPlan` exposes `build_env`/`build_secrets`/`config_cache`;
> `build-plan?environment=` and deploy hydrate non-secret variables; `COPY
> --chown=1000:1000` non-root fix; snapshot fixtures. Verified live with
> BuildKit against Zot PHP 8.5; details in `docs/07` and the loop 783 entry above.
>
> **Shipped at loop 784 — Laravel PHP runtime, Phase 3 (runtime entrypoint/container).**
> `php-entrypoint` renders runtime-only `/workspace/.env` (0600, uid 1000),
> prepares Laravel dirs, runs `php artisan optimize` after `.env` for
> `STRATUS_CONFIG_CACHE=runtime`, sizes PHP-FPM from cgroup memory
> (`PHP_FPM_MAX_CHILDREN` override), supervises Nginx 8080 + PHP-FPM with
> log forwarding and graceful TERM/INT/QUIT drain; Dockerfile sets
> `STOPSIGNAL SIGTERM`. Verified locally and in a kind Pod from Zot PHP base;
> details in `docs/07` and the loop 784 entry above.
>
> **Shipped at loop 785 — Laravel PHP runtime, Phase 4 (deploy lifecycle/PHP version/aliases).**
> `PHP_VERSION` 8.5/8.6 base-image selection (patch forms normalized,
> unsupported -> 422 on build-plan/deploy), PHP `/up` probe defaults (10s
> initial delay / 5s period), migrate default verified, and
> `DB_*`/`REDIS_*` aliases on managed/external/preview resource env secrets
> alongside `DATABASE_URL`/`REDIS_URL`; verified live on kind with a
> throwaway PHP app/env and external resources; details in `docs/07` and the
> loop 785 entry above.
>
> **Shipped at loop 786 — Laravel PHP runtime, Phase 5 (deploy lifecycle fixture/zero-downtime/rollback/wake).**
> Committed fixture `deploy/images/php/fixtures/laravel-app`, git-built and
> deployed live with default migrate, `/up`, `DB_*`/`REDIS_*` aliases,
> runtime `.env`/config cache/logs, zero-downtime redeploy/rollback, and
> scale-to-zero wake; gateway `waking`-set fix for short-timeout wake races
> (source + test; dev gateway binary not yet rebuilt). Details in `docs/07`
> and the loop 786 entry above.
>
> **Shipped at loop 787 — Laravel PHP runtime, Phase 6 (queues/scheduler/worker sizing).**
> PHP environments default to `php artisan schedule:run`; scheduler run/list
> APIs are runtime-aware; queues default to `php artisan queue:work
> --queue=<name>` with explicit/Horizon command override; queue workers inherit
> environment CPU/memory sizing with non-root security and 90 s grace; fixture
> supports `schedule:run`/`queue:work`. Details in `docs/07` and the loop 787
> entry above.
>
> **Shipped at loop 788 — Laravel PHP runtime, Phase 7 (Octane/FrankenPHP mode + worker sizing/override).**
> `PHP_RUNTIME=fpm|octane` (422 guard), `PhpServer`/`-octane-bookworm`
> FrankenPHP base variant (`Dockerfile.octane`, workflow matrix, build script
> `--server octane`), `php-entrypoint` Octane start/supervision/drain, worker
> derivation (one third of FPM pool) with `OCTANE_WORKERS` /
> `LARAVEL_CLOUD_OCTANE_WORKERS` override, fixture `octane:start` +
> `/env` fields, and live deploy/override/health/scale-to-zero wake proof.
> Details in `docs/07` and the loop 788 entry above.
>
> **Shipped at loop 789 — Laravel PHP runtime, Phase 8 (per-runtime doctor rules + surfaces).**
> PHP doctor checks (`PHP_RUNTIME`/Octane worker validation, prebuilt deploy
> command, composer/package lockfiles, PHP constraints, base extensions,
> Octane/Reverb packages via best-effort GitHub repository facts, queue/
> schedule guidance) plus effective `runtime` summary on doctor API/dashboard/
> CLI/MCP. Details in `docs/07` and the loop 789 entry above.
>
> **Shipped at loop 790 — Laravel PHP runtime, Phase 9 (fixture E2E, previews/
> scale-to-zero live verification, docs updates).** Git-built fixture deploy,
> queue/scheduler, preview branch DB copy/refresh/drop/cleanup, and
> scale-to-zero wake verified live; preview database branching now resolves
> resource/env-secret `DATABASE_URL` (explicit sealed env first, then `envFrom`
> order) with a unit test. Details in `docs/07` and the loop 790 entry above.
>
> **Shipped at loop 791 — Laravel PHP runtime follow-up: deploy-time
> `schedule:list` wake capture.** PHP deploys run `php artisan schedule:list`,
> store parsed UTC cron expressions in CR `scheduleWakeTimes`, and the operator
> wakes sleeping scale-to-zero environments at due times; scheduler APIs/
> dashboard/CLI/MCP unchanged, doctor notes `onOneServer()`. Live capture,
> redeploy replacement, sleeping-env wake (asleep through the non-due minute,
> woke at 01:15 UTC), and cleanup verified; details in `docs/07` and the loop
> 791 entry above.
>
> **Shipped at loop 792 — PHP runtime wake-time observability.** Environment
> status returns `schedule_wake_times` + `schedule_wake_count` (OpenAPI/Rust
> client), the dashboard Scaling and scheduler section lists captured wakes,
> and CLI `env-status` prints `scheduled wakes: ...`; live probe with a
> sleeping scale-to-zero environment verified API/CLI/MCP/dashboard. Details in
> `docs/07` and the loop 792 entry above.
>
> **Shipped at loop 793 — next scheduled wake timestamp.** The dependency-free
> cron helper gained `next_cron_occurrence` + `format_utc`; environment status
> returns `schedule_next_wake_at` (OpenAPI/Rust client) and the dashboard/CLI
> show the earliest next UTC wake alongside the captured list/count. Live API/
> CLI/MCP/dashboard probe verified; details in `docs/07` and the loop 793 entry
> above.
>
> **Shipped at loop 794 — Laravel PHP fixture Reverb.** Managed Reverb
> attachment runs `php artisan reverb:start` for PHP, the fixture `.env`
> renders and `/env` reports `REVERB_*`/`VITE_REVERB_*`/`PUSHER_*`, and
> `artisan reverb:start` serves the Pusher handshake so gateway WebSocket
> routing was verified live. Details in `docs/07` and the loop 794 entry above.
>
> **Shipped at loop 795 — Laravel PHP Reverb publish/fan-out.** The fixture
> `reverb:start` server is now concurrent (non-blocking `stream_select`),
> tracks Pusher channel subscriptions, answers ping/pong, and accepts
> `POST /apps/<id>/events` + `/batch_events` to broadcast event frames to
> subscribed WebSocket clients. Live 2-replica Reverb behind the gateway
> verified HTTP publish fan-out to both pods and event receipt on the
> subscribed pod; details in `docs/07` and the loop 795 entry above.
>
> **Shipped at loop 796 — Laravel PHP monorepo root-directory fixture.**
> `root_directory` is normalized and validated before interpolation into the
> generated Dockerfile (`COPY --chown=1000:1000 <root> /workspace`), exposed on
> `BuildPlan` (OpenAPI/Rust client), passed by build-plan and deploy, and used
> by GitHub detection/doctor facts; committed `fixtures/monorepo/apps/shop`
> fixture. Live on kind: in-cluster build + default migrate deploy of a
> subdirectory app succeeded (`/up` 200, `/env` db_ok, `/` release marker),
> invalid root 422, full cleanup. Details in `docs/07` and the loop 796 entry
> above.
>
> **Shipped at loop 797 — Laravel PHP negative/doctor fixtures.** Committed
> negative manifests (`fixtures/negative/unsupported-app` and
> `incomplete-app`), Rust fixture tests, Python snapshot checks, explicit fix
> wording on doctor messages, and live API/CLI/MCP verification of blockers +
> repository facts (local GitHub stub). Details in `docs/07` and the loop 797
> entry above.
>
> **Shipped at loop 798 — Laravel PHP private Composer authentication live
> proof.** Staged `COMPOSER_AUTH` reaches the build via the environment view,
> the in-cluster build Job mounts a short-lived Secret and passes
> `buildctl --secret id=composer_auth`, logs are redacted, and the live kind
> build failed with 401 without auth then succeeded with the private package
> installed and the token absent from image, layers, config env, and logs.
> Details in `docs/07` and the loop 798 entry above.
>
> **Shipped at loop 799 — Laravel PHP private npm authentication live proof.**
> `npm_token` authenticates the repository's effective npm registry from its
> `.npmrc` (fallback `registry.npmjs.org`), PHP build command chains end with
> `|| exit 1` so install failures always fail the build, and the committed
> `fixtures/private-npm` fixture proved live 401 without auth then an
> authenticated build/deploy with the token absent from logs, DB, 49 image
> layers, and config env. Details in `docs/07` and the loop 799 entry above.
>
> **Shipped at loop 800 — Laravel PHP stock Laravel 13 fixture (docs/37 §7
> item 1).** Committed real `fixtures/stock-laravel` (Laravel 13.48 + Composer/
> npm locks + real migrations/queue/scheduler/`/fixture`), live in-cluster
> build + deploy/migrate/`/up`/`/`, queue job, scheduler capture/run,
> zero-downtime v1->v2 redeploy, rollback, and cleanup; operator now defers
> the scheduler CronJob until the environment has an image. Details in
> `docs/07` and the loop 800 entry above.
>
> **Shipped at loop 802 — Laravel PHP stock fixture preview acceptance
> (docs/37 §7 item 5).** Live PR branch DB copy/refresh/drop, preview `.env`,
> isolated branch build, host routing, and cleanup on the committed
> `stock-laravel` fixture; also fixed previews to inherit the base
> environment's secrets (`<preview>-secrets`, rotation/removal sync, ownership
> GC) with two operator unit tests. Details in `docs/07` and the loop 802
> handoff entry above.
>
> **Shipped at loop 803 — Laravel PHP Horizon fixture against external
> Valkey (docs/37 §7 item 3).** Stock fixture requires `laravel/horizon`
> `^5.47` (lock v5.52.0) with published `config/horizon.php`
> (`HORIZON_MAX_PROCESSES` default 1, `minProcesses: 1`) plus
> `FailFixtureEvent` and backlog-dispatched `fixture:queue --count/--sleep`;
> live on kind: Horizon worker Deployment/pod, job processed, failed-job
> API/CLI list + retry, autoscale 1->3->1 with 60 slow jobs. Also fixed
> control-plane env resolution from attached resource secrets and Laravel PHP
> Redis queue prefix/key conventions for failed jobs, depth, purge, and
> autoscale. Details in `docs/07` and the loop 803 entry above.
>
> **Shipped at loop 805 — Laravel PHP Horizon against bundled managed
> Cache.** Verified live on kind against an operator-managed Cache
> (`horizon-managed-cache`): `<cache>-env` exposed `REDIS_URL` and all
> `REDIS_*` aliases to the app and Horizon worker pods, deployment 284 built
> and served `/up` HTTP+HTTPS 200 plus `/fixture` horizon/redis, Horizon
> processed a job, surfaced a failed job, and retried it; depth 58 matched
> the managed cache `LLEN`, autoscale 1->3->1 drained and scaled. Fixed
> `failed_jobs` pod lookup to strip the managed service FQDN
> (`.ns.svc.cluster.local`) before matching `<name>-...` pods, so retry
> works against managed Cache/Database URLs (unit test). Details in `docs/07`
> and the loop 805 entry above.
>
> **Shipped at loop 804 — environment variable merge semantics.** `PUT
> /environments/{environment}/variables` and `import_variables` stage only the
> supplied keys, so `env-set`/MCP `set_env_var` merge instead of replacing
> applied variables; CLI `env-update --env` routes through that endpoint while
> PATCH `env` keeps its documented replace semantics (OpenAPI description
> added). Live probe verified env-update variable/secret merge and env-set
> merge, then cleaned up.
>
> **Shipped at loop 807 — Rust client regeneration / `make ci` parity.**
> Regenerated `packages/api-client/rust/src/lib.rs` from `generate-rust.py`
> (removing stale `serde(default)` on `BuildPlan.root_directory`), normalized
> formatting drift in control-plane and operator source from loops 800/802/806,
> and verified `STRATUS_CI_SKIP_DISK_CHECK=1
> STRATUS_CI_TARGET=/Volumes/PortableSSD/stratus-ci-target make ci` passes
> end to end.
>
> **Shipped at loop 808 — PHP 8.6 stock Laravel fixture + default
> promotion.** PHP 8.6 FPM/Octane base images built and pushed to Zot
> (`stratus/php:{8.6-fpm-bookworm,8.6-octane-bookworm}`), with Dockerfile
> fallbacks for PHP 8.6 images without PEAR/PECL/`mbstring` (`libonig-dev` +
> `mbstring`, `phpredis` 6.4.0RC3 source build). Live on kind with
> `stock-laravel` and `PHP_VERSION` default: deployment 352 succeeded, pod
> PHP 8.6.0 (ZTS), `/up` HTTP+HTTPS 200, `/fixture` Laravel 13.48 / php 8.6.0
> / `db_ok` / migrations 4 / config cache / scheduler events, scheduler Jobs
> complete. Default moved to 8.6 across runtime spec, control plane, domain,
> Dockerfiles, and fixtures; deploy `wait_ready` now ignores stale
> `ProgressDeadlineExceeded` conditions from an earlier failed rollout (unit
> test). Details in `docs/07` and the loop 808 entry above.
>
> **Shipped at loop 809 — Octane/FrankenPHP fixture live on PHP 8.6
> default.** Deployment 353 of the committed `stock-laravel` fixture on
> `stratus/php:8.6-octane-bookworm` succeeded with PHP 8.6.0 (ZTS),
> `mbstring`/`redis`, `workers=5 (memory 512MB)`, `/up` HTTP+HTTPS 200,
> `/fixture` db_ok/migrations 4, and a 12s scale-to-zero wake
> (`sleepTimeoutSeconds: 30`); details in `docs/07` and the loop 809 handoff
> entry above.
>
> **Shipped at loop 810 — gateway `waking`-set image rebuild and short-timeout
> wake proof.** Rebuilt `gateway:linux` from the loop-786 source (Zot rust
> builder, layered on the existing image, imported into kind) and verified
> `sleepTimeoutSeconds: 5` scale-to-zero wake on the PHP 8.6 stock fixture for
> both Octane (deployment 355, 200 in 12.17s) and FPM (deployment 356, 200 in
> 13.17s); clean up complete, control plane restored to the FPM override.
> Details in `docs/07` and the loop 810 handoff entry above.
>
> **Shipped at loop 811 — doctor image provenance for git-built
> environments.** `doctor::image_is_prebuilt` + `spec_image_is_prebuilt`
> resolve prebuilt-vs-built from the matching deployment digest; git-built
> environments no longer warn `prebuilt_deploy_command` and the runtime summary
> reports the effective default deploy command. Verified live on kind with a
> git-built stock fixture and a prebuilt warning probe; details in `docs/07`
> and the loop 811 handoff entry above.
>
> **Shipped at loop 812 — Composer-only PHP build plan.** `BuildSpec::laravel_php_with`
> gates the default Node steps on `package.json` (single shell conditional
> command in the generated Dockerfile, mirrored in `php-laravel.yaml` and
> snapshots); minimal `fixtures/laravel-app` built/deployed as 359 and the
> stock Laravel Node/Vite path stayed green as 360.
>
> **Shipped at loop 812 — Composer-only PHP build plan (conditional Node
> steps).** The PHP Dockerfile now runs `if [ -f package.json ]; then npm ci &&
> npm run build; fi` after Composer, so apps without Node manifests build.
> Live-verified `fixtures/laravel-app` (no package.json) deploy **359** and a
> `stock-laravel` regression deploy **360** (npm ci + Vite build ran); details
> in `docs/07` and the loop 812 handoff entry above.
>
> **Shipped at loop 813 — script/lockfile-aware PHP Node steps.** The default
> PHP build command now runs `npm ci` only when `package-lock.json` exists and
> `npm run build` only when `package.json` declares `scripts.build`; added
> committed `fixtures/node-no-lock`, updated the runtime spec/Dockerfile
> snapshots/checks, and verified live on kind with Composer-only (deploy 361),
> lockfile-less Node (deploy 362, `fixture no-lock build ok`), and stock
> Node/Vite (deploy 363, `added 99 packages` + Vite) fixtures; details in
> `docs/07` and the loop 813 handoff entry above.
>
> **Shipped at loop 814 — PHP missing-`APP_KEY` deploy preflight.**
> `php-laravel` deploys now return a 422 with the PHP doctor's
> `missing_app_key` fix message before enqueueing when `APP_KEY` is absent
> from applied env and the environment Secret; live throwaway environments
> verified missing, Secret, inline-env, and secret-removal paths and cleaned up.
> Details in `docs/07` and the loop 814 handoff entry above.
>
> **Shipped at loop 815 — PHP `APP_KEY` from `envFrom` secrets and pending
> changes.** Shared `env_from_secret_names`/`env_from_secret_keys` helpers
> cover organization, attached-resource, and environment Secrets in operator
> order, and both doctor and deploy preflight evaluate `effective_env` with
> pending staged env edits; live org-secret, resource-secret, pending-add,
> and pending-removal probes passed and cleaned up. Details in `docs/07` and
> the loop 815 handoff entry above.
>
> **Shipped at loop 816 — PHP runtime docs surfaces refresh.** Updated docs/30
> support matrix, docs/31 roadmap, docs/18 release notes, and docs/37 phase
> table for loops 808-815 (PHP 8.6 default, Octane/FPM live fixtures, gateway
> 5s wake proof, doctor image provenance, Node gating, `APP_KEY`
> preflight/`envFrom`/pending), plus current interface counts; `make
> docs-check` passes.
>
> **Shipped at loop 817 — PHP 8.5 stock fixture regression.** Re-verified the
> committed `stock-laravel` fixture on PHP 8.5 after the 8.6 default
> promotion: deployment 364 succeeded on `stratus/php:8.5-fpm-bookworm`, PHP
> 8.5.13, Composer + Node/Vite, migrations 4, `/up` HTTP/HTTPS 200, `/fixture`
> `db_ok`/`config_cached`/`storage_writable`, scheduler wake captured; full
> cleanup and control plane restored to the 8.6 FPM override. Remaining v0.1
> blockers (published images, real host, keyless cosign, multi-node HA,
> DNS-01, Actions billing) are blocked/decision-bound.
>
> **Shipped at loop 818 — interface reference regeneration.** Regenerated
> `docs/16-interface-reference.md` from `packages/api/openapi.yaml`, the live
> MCP server, and `stratus --help`: 363 operations with `GET /deployments`,
> 291 tools, 11 prompts, 14 static + 14 templated resources, 264 OpenAPI
> component definitions (256 schemas, `RuntimeSummary` added), 307 CLI
> commands; fixed docs/17 total to 217, refreshed docs/30 and docs/18 counts,
> and indexed loops 813-818 in docs/19. Verified live (`GET /api/deployments`
> 200, `/docs/openapi.yaml` 363 operations, MCP lists match, `make docs-check`
> passes).
>
> **Shipped at loop 819 — PHP 8.5 Octane stock fixture regression.** Live
> in-cluster build/deploy of `stock-laravel` on
> `stratus/php:8.5-octane-bookworm` after the 8.6 default promotion:
> deployment 365 succeeded (manual-365, digest `sha256:72cc40c6...`), PHP
> 8.5.13 ZTS with `mbstring`/`redis`, 5 memory-derived Octane workers,
> Composer/Node-Vite build, `/up` HTTP/HTTPS 200, `/fixture` healthy,
> scheduler wake captured; cleanup and 8.6 FPM override restored. Completes
> the 8.5/8.6 × FPM/Octane fixture matrix after loops 809/817.
>
> **Shipped at loop 825 — HTTPS `www.<apex>` custom-domain certificates.**
> `certificates::dns_names` adds the `www.<apex>` SAN for apex hostnames in
> both local-CA and cert-manager issuance, and the gateway TLS SNI resolver
> serves the apex certificate for `www.<apex>` before its default. Rebuilt the
> control plane on the SSD target and the gateway Linux binary in Docker from
> the Zot rust builder, imported/rolled `gateway:linux` (`sha256:d35d3292…`);
> live throwaway app cert showed both SANs verified with the local CA, HTTPS
> `www` **308** to `https://<apex>` with `curl -L` **200** in one redirect;
> full cleanup. Tests control plane **373**, gateway **50**.
>
> **Shipped at loop 823 — `www.`→apex plus `forceHttps` single-hop redirect.**
> `www_redirect` promotes plain HTTP `www.<apex>` straight to
> `https://<apex>` when the apex route (or `GATEWAY_REDIRECT_HTTPS`) forces
> HTTPS; gateway test **49** (33 lib + 16 bin). Rebuilt/imported/rolled
> `gateway:linux` (`sha256:32e3de03…`) and live-verified `loop823.php.test` on
> the stock Laravel fixture: deployment 369, cert-manager `stratus-ca` SAN/CA
> verified, `www` HTTP **308** straight to `https://loop823.php.test/...` with
> one followed redirect to **200**, HTTPS `/fixture` healthy; full cleanup.
>
> **Shipped at loop 822 — PHP fixture custom-domain `forceHttps` redirect.**
> Live-verified `loop822.php.test` on the stock Laravel fixture (deployment
> 367, `/fixture` healthy, cert-manager `stratus-ca` SAN/CA verified, gateway
> rolled and loaded 4 per-domain certs). With `force_https=true`, plain HTTP
> `/up?probe=1` returned **308** `Location: https://loop822.php.test/up?probe=1`,
> `/fixture` **308** `https://loop822.php.test/fixture`,
> `X-Forwarded-Proto: https` **200**, HTTPS with CA **200**, and a followed
> redirect ended **200** in one hop; disabling restored HTTP/HTTPS **200**.
> Full cleanup (app 204, DB dropped, Zot manifest/dir removed, node image
> removed, 6 pods, 0 Jobs, apps `[siren]`, 4 certs, disk ~2.5 GiB free).
> Details in `docs/07` and the loop 822 handoff entry above.
>
> **Shipped at loop 821 — PHP fixture custom domain with local-CA TLS.**
> Live-verified `loop821.php.test` on the stock Laravel fixture (deployment
> 366, `/up` HTTP/HTTPS 200, `/fixture` healthy, cert-manager `stratus-ca`
> leaf SAN and CA verify OK, route table/CLI `tls.state: ok`); fixed
> `certificates::remove` to delete the cert-manager target Secret and
> `applications::delete_cascade` to remove certificates for environment
> domains on direct app deletion, both proven live. Details in `docs/07` and
> the loop 821 handoff entry above.
>
> **Shipped at loop 820 — PHP doctor repository-fact live proof for missing
> `laravel/reverb`.** Local GitHub stub via `STRATUS_GITHUB_API_URL` served
> `acme/reverbless` (no `laravel/reverb`) and `acme/reverbful`
> (`laravel/reverb: ^1.0`); managed Reverb attached by API to throwaway PHP
> envs reported `reverb_package_missing` only for the reverbless repo (API,
> CLI, and MCP matched), then everything was cleaned up and the normal control
> plane restored.
>
> Keep disk headroom in mind (~3.9 GiB free on `/` at loop 823; use the SSD
> target `/Volumes/PortableSSD/stratus-release-target` and
> `/Volumes/PortableSSD/stratus-ci-target`). Local Zot serves
> `stratus/php:{8.5-fpm-bookworm,8.5-octane-bookworm,8.6-fpm-bookworm,8.6-octane-bookworm}`.
> The dev control plane has `STRATUS_BUILD_BASE_IMAGE_PHP` set to the 8.6 FPM
> tag (restored after the loop-819 8.5 Octane probe); temporarily switch it to
> the Octane tag (and restart detached) to build Octane, then restore it. For staging HTTP checks send `Host:
> staging.siren.local`; a bare request to `127.0.0.1:18084` wakes the
> `127.0.0.1` production route. If a slice exceeds the iteration, commit a
> clean compiling stage and record the next step here.

1. ~~**Git-source builds in an in-cluster build Job**~~ (done, loop 407;
   commit pinning in 410; shared BuildKit cache in 426). Remaining: run the
   full Siren build once disk headroom allows.
2. ~~**Secrets encryption at rest, part 2**~~ (done, loops 408/414/417/418:
   release snapshots, CR variables, and staged Postgres settings are sealed, and
   `maintenance:reseal-secrets` rotates all three). The key can come from a
   mounted file or a Vault Transit ciphertext (loops 480/501); sealed-box
   storage and `etcd` encryption remain deployment choices.
3. ~~**Log retention**~~ (done, loops 409/412/413/415/420/431: hourly chunks,
   daily prune, dashboard panel, search, NDJSON export, S3 sink, and sink
   retention).
4. ~~**Generated Rust SDK**~~ (done, loop 430: 319 generated methods, request
   test, live smoke, CI regeneration check). Follow-up: typed response models
   instead of `serde_json::Value`.
5. ~~**Preview resource replication policies**~~ (done: loop 419 branches the
   database; loop 493 adds a per-resource `preview` flag and a generic toggle).
6. ~~**SSO (OIDC/SAML) and roles**~~ (done: OIDC 428/449, built-in roles 481/482,
   SAML 485-490, SCIM 483/484/496/497, named custom roles 491/492/495, explicit
   permission sets 502/503/505).
7. ~~**GitHub follow-ups**~~ (done: connection/pickers 421-423, OAuth install
   429; GitLab 434/436, Bitbucket 435/436).
8. **Shared `ReverbCluster` CRD** — blocked until `laravel-rust-reverb` gains
   Redis-backed presence (ADR-0006).
9. ~~**Multi-node/HA validation**~~ — done loop 866 (3-node embedded-etcd k3s
   + CNPG 3 instances + operator leader election + failover drills).
10. **Deployment/registry decisions** — local OCI publish and cosign signing
   are verified (loops 510/514); a public registry, keyless signing, and the
   first real install still need the hosting decision.
11. ~~**Multi-cluster targets**~~ (done, loops 609-620: cluster registry,
    application `cluster` and deploy/env/secret/command routing, managed
    resources/Reverb/previews, per-cluster edge gateway and TLS sync, real
    second kind cluster, route telemetry, edge health, and ACME via
    cert-manager).
12. **Keyless cosign / attestations** — local key signing and verification work
    (loop 514); CI keyless signing and registry attestations need an OIDC
    identity and a published registry.
13. ~~**SQS adapter**~~ (done, loop 607: external queue backend with SigV4
    depth sampling, operator env injection, CLI/MCP flags, stub-verified).
    ~~**Bundled MySQL operator**~~ (done, loops 622-628/632: provisioning,
    stats/activity/users, tuning, backups/restore/verify/clone/schedules,
    metrics exporter, version selection, dedicated exporter user).
14. ~~**Arbitrary custom permission sets**~~ (done, loops 502/503/505: 12-name
    catalog, explicit sets, API PATCH, CLI/MCP/dashboard, audit gating).
15. **First real install** — the local stack is one command (`make dev`) and the
    target cluster has `make preflight` + `docs/12`, but acceptance still needs
    a host outside this Mac.
16. ~~**More typed Rust SDK responses**~~ (done, loops 506-560: 232 models /
    271 typed methods cover every JSON response; the remaining 68 operations
    are `204`, CSV, text, NDJSON, SQL, or binary downloads).
17. ~~**ECR credential refresh**~~ (done, loop 599: SigV4
    `GetAuthorizationToken`, `<env>-ecr` settings, hourly refresh before the
    12-hour expiry, failure annotation/audit, orphan and delete cleanup, CLI/
    MCP/OpenAPI/client). A real AWS account was not used; the stub covered the
    request shape and the refresh loop.
18. ~~**Terraform provider**~~ (loops 601-606: six resources, three data
    sources, import for all, live acceptance tests, CI job, release script and
    tag workflow). Remaining: actually publishing (tag the release once
    Actions billing is restored, then list it on the registry).
19. **Build isolation hardening** — RuntimeClass plumbing, gVisor tenant
    validation, BuildKit under gVisor, no service-account tokens,
    CPU/memory/disk caps, metadata-blocking egress policies (591-600), Calico
    egress enforcement (618), admission-time image verification
    (`isolation.imagePolicy`, loop 758), and per-process (pids) limits
    (preflight check + k3s `pod-max-pids=512` guidance, loop 760) are done.
    Remaining: a real cloud metadata endpoint.
20. ~~**CLI/MCP/dashboard parity**~~ (done, loops 583-589: audit checkpoint
    panel, token rate window, platform metrics page).
21. ~~**Observability + chart hardening**~~ (done, loops 561-582: /metrics,
    ServiceMonitors/rules/dashboards, PDB/NetworkPolicy/HPA/seccomp,
    chart-check, value schema).

> Dev secrets were redacted from this file after the repo was published; the
> real local values live only in `/tmp/start-cp.sh`.
>
> **Migration gotcha:** after adding a migration, touch
> `apps/control-plane/src/app.rs` before building. The `migrations!` macro
> compiles the directory at build time and Cargo does not always re-expand it
> when only a file is added, so `migrate --force` reports "0 migrations".
>
> **Gateway rollout:** rebuild with `docker build -f services/gateway/Dockerfile
> -t gateway:linux .`, import, `kubectl rollout restart deploy/stratus-gateway`,
> then restart the 18084/18443 port-forwards (they drop).
>
> **The build Job's git needs `safe.directory`.** The emptyDir is root-owned
> while the Job runs as uid 1000, so `git rev-parse HEAD` fails with "detected
> dubious ownership". Use `git -c safe.directory=/src -C /src …` in any Job
> step that reads the clone.
>
> **Staging's deploy command failed once with `127.0.0.1:5434`** while a
> command Job in the same environment printed the correct
> `stratus-postgres:5432` URL. It did not reproduce; if a deploy command fails
> on a DB port, run `run_command` with `printenv DATABASE_URL` and retry before
> changing code.
>
> **The log sink needs a bucket resource.** Point `STRATUS_LOG_SINK_BUCKET` at
> an existing Bucket (external S3 or bundled SeaweedFS) and give the control
> plane pod access to its `<name>-env` Secret; `logs:sink --dry-run` counts
> objects without connecting.
>
> **Preview environments are derived by the operator.** When adding fields to
> `EnvironmentSpec`, keep `#[serde(skip_serializing_if = "Option::is_none")]`;
> otherwise a derived preview sends `null` for unset fields and the CRD rejects
> the apply.
>
> **API tokens have a per-minute window.** `STRATUS_API_RATE_LIMIT_PER_MINUTE`
> (default 600, `0` disables) is stored on `api_tokens` as
> `window_started_at`/`window_count`; refused calls get 429 with
> `Retry-After` and `X-RateLimit-*`. A restart does not reset the window.
>
> **Organization IP allowlists only cover organization-scoped tokens.** The
> auth middleware checks `token.organization_id`; platform-admin tokens (no
> organization) are exempt. An allowlist that does not match the client
> address denies requests even when `x-real-ip` is missing.
>
> **Audit checkpoints are range-based.** `POST /audit-logs/checkpoint` hashes
> `(from_id, up_to_id]` seeded by the previous digest; `GET /audit-logs/verify`
> recomputes the newest range. Retention pruning removes checkpoints whose
> range starts before the oldest retained row, so verification is only
> meaningful for retained history.
>
> **/metrics is unauthenticated inside the cluster.** The control plane serves
> Prometheus text at `/metrics` (Content-Type `text/plain; version=0.0.4`).
> Set `STRATUS_METRICS_TOKEN` (chart `metrics.token`) to require a bearer token.
> `/api/metrics` still requires a platform admin. ServiceMonitor and
> PrometheusRule are opt-in because they need the Prometheus Operator CRDs.
>
> **App PDBs come from the operator.** Environments with more than one replica
> (or an HPA) get `<name>` PodDisruptionBudget with `maxUnavailable: 1`;
> scaling back to one replica removes it.
>
> **The operator can exit and leave CRs unreconciled.** If a deploy sits at
> `health_checking` with no Deployment, run `pgrep -fl stratus-operator` first;
> restart it with `RUST_LOG=info STRATUS_SECRET_KEY_FILE=/tmp/stratus-key exec
> /tmp/stratus-operator` and it reconciles immediately. Loop 597 hit this after
> the operator had exited unnoticed. `make doctor` also checks the process.
>
> **gVisor is installed in the dev node.** `/usr/local/bin/runsc`, its shim,
> `gvisor-bin/`, and `RuntimeClass/gvisor` (handler `runsc`) exist; containerd
> has the `runsc` runtime stanza (backup at
> `/etc/containerd/config.toml.pre-gvisor`). Set
> `STRATUS_TENANT_RUNTIME_CLASS=gvisor` (and optionally
> `STRATUS_BUILD_RUNTIME_CLASS=gvisor`) to use it. Tenant Deployments, command
> Jobs, and the in-cluster BuildKit build Job were all validated under gVisor
> (loops 596/597); egress allowlists, per-process limits, and admission-time
> image checks remain.
>
> **Egress policies are an allow-list.** `STRATUS_BLOCK_METADATA=true`
> (chart `isolation.egress.blockMetadata`) applies one NetworkPolicy per
> environment plus `stratus-{build,command}-egress` for Jobs: DNS to
> kube-system on 53, then all egress except `169.254.0.0/16`. Turning it off
> deletes them on the next reconcile/Job. **kindnet does not enforce
> NetworkPolicy** — verify denial on Calico/Cilium before claiming the
> protection.
>
> **ECR tokens refresh themselves.** `PUT /environments/{env}/registry/ecr`
> stores the keys in `<env>-ecr` (labels `stratus.dev/registry=ecr`,
> `stratus.dev/environment`) and writes `<env>-registry`. The hourly
> `maintenance:refresh-ecr` (:35, `--dry-run` supported) rewrites the docker
> login when the token has under two hours left; failures land in
> `stratus.dev/last-error` and the audit log. `STRATUS_ECR_ENDPOINT` points the
> call at a stub. Deleting the application removes both registry Secrets, and
> the refresh deletes secrets whose environment no longer exists.
>
> **Tenant pods have no Kubernetes API token.** App, canary, queue, scheduler,
> Reverb, command, and build pods set `automountServiceAccountToken: false`.
> Builds and commands also carry CPU/memory/ephemeral-storage requests and
> limits (`STRATUS_BUILD_*`, `STRATUS_COMMAND_*`; chart `isolation.build.*` and
> `isolation.commands.*`). Kubernetes enforces the memory limit (OOM kill) and
> the ephemeral-storage limit (eviction), so a runaway build or command is
> killed instead of starving the node or filling its disk. Check with
> `kubectl get pod … -o jsonpath='{.spec.automountServiceAccountToken}'` and
> `kubectl exec … -- ls /var/run/secrets/kubernetes.io/serviceaccount`.
>
> gVisor is installed in the dev node; see the gotcha below. **Runtime
> isolation is opt-in.** `STRATUS_BUILD_RUNTIME_CLASS` applies to
> build Jobs; `STRATUS_TENANT_RUNTIME_CLASS` applies to app/canary/queue/
> scheduler/Reverb pods and command Jobs. Empty keeps the default runtime.
> Databases, caches, backups, and the wake proxy never get the tenant class.
>
> **Chart validation:** `make chart-check` runs lint plus four render
> variants and parses the YAML; `values.schema.json` types the main values.
>
> **Chart hardening is opt-in except PDBs.** `networkPolicy.enabled`,
> `autoscaling.controlPlane.enabled`, and ServiceMonitor/rules default off;
> PDBs render only when a component has more than one replica. Seccomp
> `RuntimeDefault` is always set on the control plane, gateway, and operator.
>
> **OIDC uses `userinfo`, not the ID token.** `STRATUS_OIDC_*` enables the
> login link; the access token is checked against `userinfo_endpoint` and the
> ID token is not parsed. Provisioned users join
> `STRATUS_OIDC_ORGANIZATION` (or the first organization) as `member`.
>
> **Reseal before dropping a key.** After changing `STRATUS_SECRET_KEY`, set
> the old value in `STRATUS_SECRET_KEY_PREVIOUS` for both the control plane and
> the operator, run `maintenance:reseal-secrets` (dry run first), and only then
> remove the previous key. The pass is idempotent and does not roll pods when
> the plaintext is unchanged.
>
> **Sensitive CR env values are sealed.** Read `/spec/env` through
> `services::secrets_at_rest::open_value` (control plane) or
> `stratus_secrets::open` (operator); do not assume plaintext. New writes go
> through `seal_env`/`seal_pending_env`. The operator needs the same
> `STRATUS_SECRET_KEY` (or `APP_KEY`) as the control plane; the chart passes
> both through `stratus-secrets`.
>
> **Long builds go through `scripts/build-watchdog.py`.** It checks free
> space, clears a stale target lock when no cargo process is running, kills a
> build past its timeout, and prints elapsed/free space. Use
> `STRATUS_TARGET_DIR`/`target-dir` to reuse one warm target instead of a new
> per-loop directory. The 2026-12-09 pass lost 5 h 19 m to a `cargo build`
> waiting on a lock left by a disk-full link failure.
>
> **OrbStack can stop under disk pressure.** It stopped twice this pass; the
> kind node, Zot, port-forwards, and the operator need restarting, and the
> control plane reconnects after the DB forward is back. Always remove
> `CARGO_TARGET_DIR` directories (`loopNNN-target`) and `~/.cargo/build` (the
> Siren `build-dir` cache can regrow to 17 GB) before large builds.
>
> **Zot on the external SSD needs a fresh bind tree after a remount.** When
> `/v2/_catalog` returns 503 and the container logs `Path not found:
> /var/lib/registry/siren` (top-level `ls` works but subdirectory reads fail,
> even after a container restart), copy the `siren` and `stratus` repo dirs
> into a fresh `/Volumes/PortableSSD/stratus-zot/registry` directory, restart
> `stratus-zot`, and drop the 3.4 GB `_trivy` cache. Loop 779 restored Zot this
> way; it now holds `stratus/rust:1.100-bookworm`, `siren:manual-180`, and
> `siren:manual-250`. `moby/buildkit:rootless` is loaded in Docker (Docker Hub
> pulls are blocked); start the container on demand with the recipe in
> **BuildKit full build setup**.
>
> **Retained logs are chunks, not a stream.** `log_archives` rows are capped at
> `STRATUS_LOG_ARCHIVE_MAX_BYTES` (default 512 KB) and capture is incremental
> from the newest chunk. A pod with no new lines yields `skipped`, not an
> empty row. `STRATUS_LOG_RETENTION_DAYS=0` disables both the hourly capture
> and the daily prune.
>
> **Deployment snapshots are encrypted at rest.** `services/snapshots.rs`
> seals new snapshots with `STRATUS_SECRET_KEY` (or `APP_KEY`), prefix
> `enc:v1:`. Always read them through `snapshots::open`/`open_json`; parsing
> `deployment.config` directly yields ciphertext. Legacy plaintext passes
> through, and decrypt tries `STRATUS_SECRET_KEY_PREVIOUS`, `APP_PREVIOUS_KEYS`,
> then `APP_KEY`.
>
> **Missing kind node containerd snapshot dirs show up as pod mount
> failures.** After a disk-full/restart episode,
> `/var/lib/containerd/io.containerd.snapshotter.v1.overlayfs/snapshots/<id>`
> can be missing while metadata still references it; pods fail with `failed to
> mount: no such file or directory` or `CreateContainerError`. Restore the
> layer tar from the content store into that `fs` dir with `ctr -n k8s.io
> content get <blob> | tar --xattrs --xattrs-include='*' --numeric-owner -xf -
> -C <dir>/fs` (without xattrs `newuidmap`/`newgidmap` lose capabilities and
> BuildKit fails `Could not set caps`), then reload/import the image.
>
> **Git builds run in a Job, not a BuildKit git context.** With
> `--opt context=<git-url>#<ref>` the frontend always reads the repository's own
> `Dockerfile`; a marker test in loop 403 confirmed it. Loop 407 ships
> `services/build_job.rs`: an init container clones into an emptyDir, the
> generated Dockerfile is a ConfigMap, and `moby/buildkit:rootless` starts an
> ephemeral daemon via `buildctl-daemonless.sh` as a privileged uid-1000
> container. Cleanup uses foreground propagation; the metadata file is
> pretty-printed, so read the digest from the appended logs rather than parsing
> the whole stream. `auto` mode keeps a bare repository name (Siren's `siren`)
> on the local-source path.
> A cluster build needs the registry and any base image over plain HTTP in the
> Job's `buildkitd.toml`; the Job derives the registry host from the image name.
>
> **HTTP registries need a BuildKit daemon config**, not just
> `registry.insecure=true` on the output: base-image pulls fail with
> `server gave HTTP response to HTTPS client` until the daemon has
> `[registry."host:port"] http = true`. The dev setup mounts
> `/etc/buildkit/buildkitd.toml`.
>
> **MinIO images are no longer anonymously pullable** (Docker Hub and quay both
> return 401/denied). Bundled object storage uses `chrislusf/seaweedfs` with an
> S3 identity ConfigMap; SeaweedFS serves S3 on 8333.
>
> **Host-run registry clients need a different address.** `host.docker.internal`
> does not resolve from the macOS shell, so a control plane pruning or writing
> to the dev Zot uses `STRATUS_REGISTRY_URL=http://127.0.0.1:5050` (in-cluster
> it defaults to `http://$STRATUS_REGISTRY`).
>
> **Deleting command Jobs must use foreground propagation.** The API default
> orphans the pods; `CommandTarget::delete_for` sets
> `PropagationPolicy::Foreground` so completed command pods leave with the
> environment.
>
> **Sentry's combined tracing layer is deprecated but still needed for error
> events.** Use `#[allow(deprecated)] logging.layer(sentry_tracing::layer())`;
> `LogLayer` requires the `logs` feature and emits structured logs, and
> `SpanLayer` captures transactions.
>
> **`docker cp` from the kind node container fails** ("Could not find the file")
> on this OrbStack setup; stream instead:
> `docker exec stratus-control-plane cat /path > local`.
>
> **Do not prune images that scaled-to-zero deployments need.** `crictl rmi
> --prune` removed `siren:linux` while production and PR 7 were asleep, so
> wake failed with `ErrImagePull`. Re-tag from an image already in the node:
> `docker exec stratus-control-plane ctr -n k8s.io images tag
> host.docker.internal:5050/siren:manual-180 docker.io/library/siren:linux`
> (then request the host to wake it).
Session/harness improvements are tracked separately in
`docs/09-session-performance.md` (**Future improvements**): upgrade opencode,
log rotation, periodic `VACUUM`, pruning finished sessions past ~500 MB, and
diagnosing the stream stalls if they persist with CPU headroom.

## Key files

- `apps/control-plane/src/` — routes, handlers, services, models, middleware
- `services/operator/src/` — CRDs, builders, reconcilers
- `services/gateway/src/` — dynamic routes, proxy, wake, WS
- `apps/cli/src/main.rs`, `apps/mcp/src/main.rs`
- `deploy/helm/stratus/crds/stratus.yaml`
- `docs/07-m1-cluster-validation.md` — detailed validation record
- `docs/38-releasing-and-publishing.md` — pre-release publishing, verification, and future release runbook
- `docs/06-m0-scaffold.md` — scaffold and remaining work
## Follow-up upgrades

- **GitHub Actions Node 24 upgrade (after loop 827).** GitHub annotations
  flagged Node.js 20 deprecation on `actions/checkout@v4`,
  `actions/upload-artifact@v4`, `azure/setup-helm@v4`, `actions/setup-go@v5`,
  the docker actions, and the cosign action. Upgraded every workflow action to
  a Node 24-compatible release: `actions/checkout@v7`,
  `actions/upload-artifact@v7`, `actions/setup-go@v7`,
  `azure/setup-helm@v5`, `docker/setup-qemu-action@v4`,
  `docker/setup-buildx-action@v4`, `docker/login-action@v4`, and
  `sigstore/cosign-installer@v4.1.4` (latest release; no v4 major tag).
  `dtolnay/rust-toolchain@1.100` is a composite action with no Node runtime.
  Updated the workflow snapshot assertions in
  `scripts/test-release-publishing.py`; verified each action's `action.yml`
  uses `node24`, `actionlint` passes, and `scripts/test-release-publishing.py`
  + `scripts/test-php-image.py` pass. Remaining deprecated-version audit:
  active images use Rust 1.100, PHP 8.5/8.6 (8.3/8.4 not published), Node 22/24,
  Debian bookworm, and supported Kubernetes ranges; PHP 8.4/8.3 legacy tags are
  intentionally not built.

- **Pre-release tag policy (after loop 830).** `Images` on `main` now publishes
  runtime images only with the moving dev alias `main` and immutable full
  commit `sha-<40 hex>` tags; semantic version tags such as `0.1.0` are
  reserved for future tagged releases (none exist yet). The `chart` job
  publishes a unique dev prerelease `<chart-version>-dev.g<full SHA>` via
  `STRATUS_CHART_VERSION` in `scripts/chart-publish.sh`; versioned chart
  releases are reserved for tags. `rehearse-ghcr-install.sh` accepts
  `STRATUS_CHART_VERSION` and `STRATUS_IMAGE_TAG` for dev chart/tag pairs.
  `scripts/test-release-publishing.py` asserts no mutable version tag is
  published from main; `scripts/test-ghcr-rehearsal.py` covers custom
  chart/tag resolution. Legacy GHCR tags `0.1.0`, `main`, short `sha-*`, and
  `charts/stratus:0.1.0` created before this change remain until a package
  cleanup and are not release artifacts.
