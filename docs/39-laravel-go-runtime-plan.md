# Laravel Go runtime support — plan (v0.4)

> **Status: Phase 0–11 shipped; v0.4.0 released 2026-12-22 (loop 888).**
> Development enabled 2026-12-22 (ADR-0013).
> Phase 0 runtime abstraction shipped in loop 873; Phase 1 Go base image
> shipped in loop 874; Phase 2 (build plan + generated Dockerfile) shipped in
> loop 875; Phase 3 (deploy lifecycle wiring) shipped in loop 876; Phase 4
> (committed fixture + live build/deploy) shipped in loop 877; Phase 5
> (queues and workers) shipped in loop 878; Phase 6 (scheduler and wake
> capture) shipped in loop 879; Phase 7 (doctor rules + runtime summary)
> shipped in loop 880; Phase 8 (previews and database branches) shipped in loop
> 881; Phase 9 (managed Reverb + WebSockets) shipped in loop 882; Phase 10
> stock starter fixture + full kind acceptance shipped in loop 883 and
> temporary Hetzner fresh-host acceptance on main images shipped in loop 885;
> the fresh-host staged-env-removal finding was fixed in loop 886; Phase 11
> docs/release prep shipped in loop 887; tag `v0.4.0`/Release workflow and
> acceptance host upgrade completed in loop 888.
> Laravel Go is beta: this plan targets Go 1.27+, module `go.laravel.com`,
> starter `github.com/laravel/go` (0.x), framework `github.com/laravel/go-framework`
> (latest tag `v0.5.0`, 2026-12-22). Pin fixtures and docs to tested versions;
> do not claim compatibility with untested future tags.
>
> Related: `docs/37-laravel-php-runtime-plan.md` (the v0.3 runtime pattern),
> `docs/31-roadmap.md` (v0.4), `docs/30-support-matrix.md`,
> `docs/adr/0013-laravel-go-runtime-order.md`, `docs/adr/0002-runtime-provider-abstraction.md`.

## 1. Goal and non-goals

**Goal:** a Laravel Go application deploys from GitHub to a Stratus
environment with the same contract as Laravel Rust/PHP: isolated build,
`/up` health, migrations, zero-downtime deploy/rollback, queue workers,
scheduler, managed Postgres/Valkey, previews, scale-to-zero, managed Reverb,
logs/usage, doctor, CLI/API/MCP/dashboard surfaces, and a fresh-host
acceptance on a published release.

**Non-goals for v0.4:**
- Node/Next, Python, or Ruby runtimes.
- Laravel Cloud-only features (`cloud` queue driver, managed platform
  services outside Stratus).
- Arbitrary Go frameworks or Dockerfiles; detection is Laravel Go-specific.
- Shared Reverb presence across replicas (upstream-blocked, ADR-0006).
- Supporting every Laravel Go beta version; test and document the pinned
  matrix.

## 2. What Laravel Go actually is (facts to build against)

Verified from `laravel/go` (0.x), `laravel/go-framework` (0.x, v0.5.0) and
`laravel.com/go/docs` on 2026-12-22:

- **Starter layout:** `go.mod` (`module app`, `go 1.27`, `require go.laravel.com
  v0.4.0`), `main.go`, `bootstrap/app.go`, `routes/{web,api,channels}.go`,
  `handlers/`, `commands/`, `jobs/`, `listeners/`, `models/`, `database/`,
  `services/`, `resources/`, `public/`, `storage/`, `tests/`, `package.json`
  (Inertia React + Vite Plus; Node `^22.18 || ^24.11 || >=26`), `vite.config.ts`.
- **Build:** `npm ci`/`npm run build` (when a `package.json` has a build
  script), then `go build -o app .`; Inertia SSR uses `npm run build:ssr` and
  `INERTIA_SSR=true`.
- **Runtime layout:** single binary plus `public/` and `storage/` next to it;
  start from the app directory or set `APP_BASE_PATH`. Server defaults to
  `127.0.0.1:8000`; set `SERVER_HOST=0.0.0.0`, `SERVER_PORT=8080`.
  `APP_ENV=production`, `APP_DEBUG=false`, `APP_KEY` (base64 key), `APP_URL`,
  `DATABASE_URL`; `LOG_CHANNEL=stderr` is supported.
- **Health/lifecycle:** `/up` returns 200 after startup; SIGTERM drains for up
  to `SERVER_SHUTDOWN_TIMEOUT` seconds (default 20s); `SERVER_MAX_CONNECTIONS`
  and `SERVER_BODY_TIMEOUT` are tunable.
- **Commands:** `./app migrate --force`, `./app key:generate --show`,
  `./app queue:work --queue=<name>`, `./app schedule:run`,
  `./app schedule:work`, `./app schedule:list [--json]`,
  `./app reverb:start`, `./app queue:restart`, `./app queue:failed`,
  `./app queue:retry`, `./app down`/`up`.
- **Queues:** database, Redis, SQS, sync; `QUEUE_CONNECTION`,
  `REDIS_URL`/`REDIS_QUEUE_*`, `DB_QUEUE_*`; failed jobs table
  `failed_jobs`; worker concurrency/options and graceful restart supported.
- **Scheduler:** `commands/schedule.go` `Schedule(ctx, *schedule.Schedule)`;
  UTC cron expressions; `OnOneRunner`/`WithoutOverlapping` use a shared cache
  lock (`UseCache(cache.Use("database"))`); sub-minute tasks keep
  `schedule:run` alive for the rest of the minute; `schedule:list --json`
  exists for tooling.
- **Reverb/broadcasting:** built-in Pusher-protocol `reverb:start`
  (`REVERB_APP_ID/KEY/SECRET`, `REVERB_HOST/PORT/SCHEME`,
  `REVERB_SERVER_*`, `VITE_REVERB_*`); docs mark it single-process/local,
  same caveat as Rust/PHP managed Reverb.
- **Frontend:** Inertia + React/Vue/Svelte with Vite Plus (`vp build`),
  TypeScript, Tailwind; Node build step is optional for API-only Go apps.
- **Env/config:** `APP_*`, `DATABASE_URL`, `DB_*`, `REDIS_URL`, `REDIS_*`,
  `SESSION_DRIVER`, `CACHE_STORE`, `QUEUE_CONNECTION`, `BROADCAST_CONNECTION`,
  `FILESYSTEM_DISK`, `MAIL_*`, `REVERB_*`, `INERTIA_SSR`, `LOG_*`.

## 3. Compatibility contract (target)

| Concern | Contract |
|---|---|
| Runtime id | `laravel-go` (spec `packages/runtime-specs/laravel-go.yaml`) |
| Detection | `go.mod` present and requires `go.laravel.com` (also accept legacy `github.com/laravel/go-framework` for the beta transition) |
| Go version | 1.27 minimum/default; read `go` directive in `go.mod`; unsupported versions return 422 on build-plan/deploy |
| Node version | Node 24 or 26 for frontend build (matching Stratus base images); read `package.json` engines as guidance |
| Base image | `ghcr.io/flakolefluk/stratus/go:1.27-trixie`, manifest key `go`; local override `STRATUS_BUILD_BASE_IMAGE_GO` |
| Workdir/port/user | `/workspace`, `8080`, `1000:1000` |
| Build | `npm ci` (only with lockfile) + `npm run build` (only with `scripts.build`) + `go build -o /usr/local/bin/app .`; caches for Go module/build and npm; no runtime secrets in layers |
| Start | `/usr/local/bin/app`; `SERVER_HOST=0.0.0.0`, `SERVER_PORT=8080`, `APP_ENV=production`, `APP_DEBUG=false`, `APP_BASE_PATH=/workspace` |
| Deploy | `/usr/local/bin/app migrate --force` (once per deploy) |
| Health | `/up` startup 2s × 60, readiness 5s × 6, liveness 10s × 3 |
| Queue | `/usr/local/bin/app queue:work --queue={queues}`; database/redis/sqs; 90s termination grace; `queue:restart` on deploy/rollback |
| Scheduler | `/usr/local/bin/app schedule:run` every minute (CronJob) or `schedule:work`; capture `schedule:list --json` wake times at deploy |
| Reverb | `/usr/local/bin/app reverb:start`; inject `REVERB_*`/`PUSHER_*`/`VITE_REVERB_*`; single-process caveat |
| Filesystem | `storage/` ephemeral per replica; S3-compatible disk for uploads |
| Scale-to-zero | web supported; queue workers and durable workflows stay awake |
| Secrets | auto `APP_KEY` (base64) when absent, sealed env/secret injection, missing-`APP_KEY` deploy 422 preflight |

## 4. Work breakdown (loop-sized slices)

Phases proceed in order; each phase is one or two loops with unit tests plus
live kind verification where applicable. Estimated total: **~16–24 loops**.

| Phase | Slice | Deliverables / acceptance | Est. loops |
|---|---|---|---:|
| 0 | **Runtime abstraction** | **Shipped loop 873:** `packages/runtime-specs/laravel-go.yaml`; `RuntimeKind::LaravelGo` (`laravel-go`) parse/default/error message; detection from `go.mod` + `go.laravel.com`/legacy `github.com/laravel/go-framework`; create/update/import/export validation; build-plan dispatch seam (initial single-stage Go Dockerfile to be expanded in Phase 2); doctor dispatch; OpenAPI enum/CLI/MCP/dashboard runtime surfaces; unit tests and docs/30 row. No live deploy yet. | 1–2 |
| 1 | **Go base image** | **Shipped loop 874:** `deploy/images/go/Dockerfile` multi-stage (`golang:1.27-trixie` builder with NodeSource Node 26 + npm 12.2.3; `debian:trixie-slim` runtime with ca-certificates/tzdata/git, copied Go + Node toolchain, non-root 1000:1000, `/workspace` with `public`/`storage`, `GOTOOLCHAIN=local`, `CGO_ENABLED=0`); `scripts/build-go-image.sh` local/Zot/kind path; Images `go-base`/`go:1.27` matrix + SBOM/signing/Trivy; release manifest base-image key `go` in `assemble-release.sh`/`verify-release.py`/dry-run/control-plane pin parser; `scripts/test-go-image.py` snapshot checks. Built, smoked, pushed to local Zot and run in kind using the Zot tag. | 1–2 |
| 2 | **Build plan + Dockerfile** | **Shipped loop 875:** multi-stage Laravel Go Dockerfile (`AS build`: `COPY --chown=1000:1000`, gated `npm ci`/`npm run build`, `CGO_ENABLED=0 go build -o app .`, cache mounts `/go/pkg/mod`, `/tmp/go-build`, `/home/app/.npm` with `uid=1000,gid=1000`, optional `npm_token` BuildKit secret, temporary non-secret Vite build `.env` removed before commit; `AS runtime`: copies only binary -> `/usr/local/bin/app`, `public/`, `storage/`); control-plane Go plans filter build env and declare `npm_token`; deploy/preview scheduling supply build env for Go; `STRATUS_BUILD_BASE_IMAGE_GO` + manifest pin; Go Dockerfile snapshots and build-plan tests; live build-plan + real docker build verified. | 2–3 |
| 3 | **Deploy lifecycle wiring** | **Shipped loop 876:** `runtime_env_defaults` (`APP_ENV`/`APP_DEBUG`/`APP_URL` + Go `APP_BASE_PATH=/workspace`, `SERVER_HOST=0.0.0.0`, `SERVER_PORT=8080`, safe empty `DB_CONNECTION`) used by environment creation, previews, and deploy rollout; generated `APP_KEY` at creation + missing-`APP_KEY` 422 deploy preflight/doctor blocker (`./app key:generate --show`, honors pending env and `envFrom` secrets); managed/external/preview URL + `DB_*`/`REDIS_*` aliases and explicit `QUEUE_CONNECTION`/`CACHE_STORE`/`SESSION_DRIVER`/`BROADCAST_CONNECTION` passthrough verified; doctor runtime summary; tests. | 2 |
| 4 | **Committed fixture + live build/deploy** | **Shipped loop 877:** `deploy/images/go/fixtures/laravel-go-app` (minimal `go.laravel.com v0.5.0` app with `go.mod`/`go.sum`, `/up`, `/`, `/fixture` reporting Go/framework/DB/migrations/events/failed-jobs/queue/cache/session/scheduler/env, SQLite-backed tests, framework + `fixture_events` migrations, `fixture:heartbeat` command and schedule); in-cluster git build, default `/usr/local/bin/app migrate --force`, `/up` HTTP/HTTPS 200, `/fixture` live DB/queue/cache reporting, logs, zero-downtime v1→v2 redeploy, rollback, scale-to-zero wake (13s); cleanup. | 2–3 |
| 5 | **Queues and workers** | **Shipped loop 878:** Go queues default to `/usr/local/bin/app queue:work --queue=<name>` (explicit overrides win); worker Deployments inherit environment sizing, non-root/no-escalation, and 90 s grace; deploy/rollback run runtime-specific `queue:restart` as a best-effort one-shot Job (`/usr/local/bin/app queue:restart` for Go, `php artisan queue:restart` for PHP) so shared-cache workers exit after the current job; failed-jobs list works from the shared table and Go retry/retry-all exec `/usr/local/bin/app queue:retry <job_id>` in a running environment app pod (container selection skips sidecars; framework handles database/Redis/SQS payload and key layout); Redis purge also clears Go's companion queue keys; fixture dispatches `RecordFixtureEvent` and `FailFixtureEvent` via `/fixture/queue` and `/fixture/fail`; live with managed Postgres + managed Valkey verified queue processing, failure recording, retry, retry-all, depth/purge, and worker restart. | 2 |
| 6 | **Scheduler and wake capture** | **Shipped loop 879:** Laravel Go defaults to `/usr/local/bin/app schedule:run` in the scheduler CronJob and `schedule:list` on API/dashboard commands; deploy capture uses runtime-aware commands (PHP `php artisan schedule:list`, Go `/usr/local/bin/app schedule:list --json`); `parse_schedule_list` accepts the verified framework JSON array of `{"expression": ...}` objects (tolerating console warning prefixes) with the PHP text-table fallback, feeding `scheduleWakeTimes`; operator sleeping-env wake at due UTC cron verified on the Go fixture (captured `["* * * * *"]`, CronJob heartbeat event, operator `waking sleeping environment for scheduled task`); Go doctor guidance names `UseCache("database")` + `CACHE_STORE=database` for `OnOneRunner`/`WithoutOverlapping`; fixture feature test for `schedule:run`. | 2 |
| 7 | **Doctor rules + runtime summary** | **Shipped loop 880:** Go doctor checks for missing/unsupported Go version (`GO_VERSION` env blocker + `go.mod` `go` directive), `APP_KEY`, `APP_DEBUG=true`, `SERVER_HOST` not `0.0.0.0`, `QUEUE_CONNECTION=database` with multiple replicas, `CACHE_STORE=memory` with scheduler locks (`scheduler: true`), `FILESYSTEM_DISK=local` with uploads, `BROADCAST_CONNECTION=log` with Reverb attached, missing `go.laravel.com` dependency, missing `go.sum`/`package-lock.json`, build guidance; `GO_VERSION` normalized (`1.27`/`1.27.x`) in build plan and deploy preflight 422; `go_version` in effective runtime summary on API/dashboard/CLI/MCP; negative fixtures under `deploy/images/go/fixtures/negative`; tests. | 1–2 |
| 8 | **Previews and database branches** | **Shipped loop 881:** runtime-aware branch DB env (`sync_database_aliases_for_runtime`/`apply_branch_database` keeps Go `DB_CONNECTION` empty while updating `DATABASE_URL`/`DB_*` aliases; explicit overrides preserved); preview native builds from PR branch, preview env/secret inheritance (`APP_KEY`), branch DB copy/refresh/drop, host routing, signed GitHub webhook create/close flow, cleanup; fixture `/fixture/record` isolation check; live kind acceptance on the Go fixture. | 1–2 |
| 9 | **Managed Reverb + WebSockets** | **Shipped loop 882:** Reverb attachment runs `/usr/local/bin/app reverb:start` for `laravel-go`; injects `REVERB_*`/`PUSHER_*`/`VITE_REVERB_*`; fixture `/fixture` reports the 17 aliases + `reverb_configured`/hosts, `/fixture/broadcast` publishes immediately through the configured broadcaster, and `routes/channels.go` authorizes private `fixture.demo`; live kind proof of gateway WebSocket handshake, public/private subscribe, ping/pong, and app-side publish fan-out; single-process caveat documented. | 1–2 |
| 10 | **Stock starter fixture + full acceptance** | **Fixture + full kind acceptance shipped loop 883:** pinned `laravel/go` starter (`c849ba1`, Go 1.27, `go.laravel.com v0.5.0`) under `deploy/images/go/fixtures/stock-go` with Inertia React + Vite Plus frontend (`package.json`/lock, `vite.config.ts`, `resources/js/pages/Welcome.tsx`, `resources/views/app.html`), starter migrations/commands/tests plus fixture routes (`/fixture` reports frontend manifest/entry, DB/migrations/events/failed jobs/queue/cache/session/scheduler; `/fixture/record`, `/fixture/queue`, `/fixture/fail`), `fixture:heartbeat` every minute, SQLite test-only, snapshot checks in `scripts/test-go-image.py`; live kind acceptance on throwaway `loop883-go` (in-cluster build ran `npm ci` + `npm run build` + `go build`; frontend assets served as `/build/assets/app-*.js`; deploy/migrate 5 tables, queue processing + failed-job retry, `schedule:list --json` capture of `["* * * * *","0 * * * *"]`, CronJob heartbeat, preview branch DB copy/isolation/drop, redeploy/rollback, wake from 0 pods, doctor 0 blockers). **Fresh-host acceptance shipped loop 885:** temporary Hetzner cpx32 `stratus-go-probe` installed k3s/Helm/cosign, verified keyless main-image signatures, ran public Let's Encrypt console/app/preview TLS, stock-go build/deploy/migrate/frontend/queue/failed-job retry/scheduler/preview branch DB copy+refresh+drop/zero-downtime redeploy+rollback/scale-to-zero wake 11.79s/Reverb attach/doctor 0 blockers; host deleted after cleanup. Staged runtime-default removal finding fixed loop 886. | 2–3 |
| 11 | **Docs, surfaces, release prep** | **Shipped loop 887:** CLI/MCP/OpenAPI/Rust client/dashboard runtime surfaces (Phases 0/7/10); docs/12, docs/17, docs/18, docs/20, docs/23, docs/28, docs/30, docs/31, docs/38, docs/39 refreshed; v0.4.0 release notes + upgrade notes (no new migrations/CRDs); v0.4.0 version bump across manifests/charts/installer/OpenAPI/client/release tests, CHANGELOG; CI/Images verification. **Released loop 888:** tag `v0.4.0` on `d1753a01`, Release workflow `51160932887`, GitHub Release 7 assets, bundle verified offline, GHCR digests match, keyless signatures verified, `stratus-acceptance` upgraded to chart `0.4.0` revision 18 with data preserved. | 1–2 |

## 5. First loops (start here)

1. ~~**Phase 0:** `packages/runtime-specs/laravel-go.yaml`; `RuntimeKind`,
   detection, create/update/import/export validation, build-plan dispatch
   seam, doctor dispatch, OpenAPI/CLI/MCP/dashboard surfaces, tests~~ Done
   loop 873.
2. ~~**Phase 1:** `deploy/images/go/Dockerfile` + local build script
   + Images workflow matrix + SBOM/scan + release-manifest base-image `go` +
   tests; build and run the fixture binary in the image on kind~~ Done loop
   874.
3. ~~**Phase 2:** finalize `BuildRuntime::LaravelGo` + generated Dockerfile
   (npm/go commands, Go/npm cache mounts, multi-stage binary/public/storage
   copy, non-secret build env) + snapshot tests + build-plan endpoint live
   check~~ Done loop 875.
4. ~~**Phase 3:** deploy lifecycle wiring — runtime env defaults (`APP_BASE_PATH`,
   `SERVER_*`, `APP_ENV`, `APP_DEBUG`), `APP_KEY` generation + missing-key 422
   preflight, resource env aliases, doctor summary~~ Done loop 876.
5. ~~**Phase 4:** committed Laravel Go fixture + live in-cluster git
   build/deploy, default migrate, `/up` HTTP/HTTPS, logs, zero-downtime
   redeploy/rollback, and scale-to-zero wake~~ Done loop 877.
6. ~~**Phase 5:** queues and workers — default
   `/usr/local/bin/app queue:work --queue={queues}`, database/redis/sqs
   support, worker pod sizing/security/90s grace, `queue:restart` on
   deploy/rollback, failed-jobs list/retry via control-plane exec, fixture
   queued job + failed job + retry; live with managed Valkey and Postgres~~
   Done loop 878.
7. ~~**Phase 6:** scheduler and wake capture — default
   `/usr/local/bin/app schedule:run`; runtime-aware `schedule:list`; deploy-time
   `schedule:list --json` parser -> `scheduleWakeTimes`; operator sleeping-env
   wake at due UTC cron; fixture scheduled task and sleeping-env wake;
   `OnOneRunner`/`WithoutOverlapping` + `UseCache("database")` doctor
   guidance~~ Done loop 879.
8. ~~**Phase 7:** doctor rules + runtime summary — Go-specific checks
   (unsupported Go version, `APP_DEBUG=true`, `SERVER_HOST` not `0.0.0.0`,
   `CACHE_STORE=memory` with scheduler locks, `FILESYSTEM_DISK=local` uploads,
   `BROADCAST_CONNECTION=log` with Reverb attached, missing `go.laravel.com`
   dependency, package/lockfile build guidance), effective runtime summary on
   API/dashboard/CLI/MCP, negative fixtures, tests~~ Done loop 880.
9. ~~**Phase 8:** previews and database branches — preview build from PR
   branch, preview env/secret inheritance, branch DB copy/refresh/drop +
   `DATABASE_URL`/aliases, host routing, PR comment/webhook flow, cleanup;
   Go fixture preview acceptance on kind~~ Done loop 881.
10. ~~**Phase 9:** managed Reverb + WebSockets — `/usr/local/bin/app
    reverb:start` Reverb CR command, `REVERB_*`/`PUSHER_*`/`VITE_REVERB_*`
    injection, fixture `/fixture/broadcast` + private channel authorization,
    gateway WebSocket subscribe/ping/pong/publish fan-out live on kind, single-
    process caveat documented~~ Done loop 882.
11. ~~**Phase 10 (kind slice):** stock starter fixture + full kind acceptance —
    pinned `laravel/go` starter with Inertia React/Vite Plus build under
    `deploy/images/go/fixtures/stock-go`, snapshot checks, live build/deploy/
    migrate/frontend assets/queue/scheduler/preview/rollback/wake/doctor
    acceptance~~ Done loop 883. ~~Temporary Hetzner fresh-host acceptance on
    main images~~ Done loop 885 (finding fixed loop 886). ~~Phase 11 release
    prep~~ Done loop 887; tag/Release awaits owner approval.

## 6. Decisions and risks

- **Go module/tag drift:** the committed fixture pins `go.laravel.com v0.5.0`
  with `go.sum` (the current `laravel/go` `0.x` starter also pins v0.5.0);
  `scripts/test-go-image.py` asserts the pin. To bump it, change `go.mod`, run
  `go mod tidy` in the fixture directory, update the snapshot test, and run
  `go test ./...`. Document breaking changes; do not auto-upgrade user apps.
- **SQLite test-only dependency:** the fixture's production `bootstrap.Options`
  registers only `postgres.Driver`; `tests.New` appends `sqlite.Driver` for
  in-memory tests. Keep it that way so production builds do not download or
  compile the large `modernc.org/sqlite` module and images stay small.
- **Runtime id:** `laravel-go` matches `laravel-rust`; keep `php-laravel`
  unchanged for compatibility. Document the id in runtime specs/OpenAPI.
- **Base image toolchain:** Go 1.27+ and Node 24/26; confirm Vite Plus (`vp`)
  works from the npm build step with the base image's Node/npm and lockfile;
  keep Node steps optional for API-only apps.
- **CGO:** Laravel Go's default stack uses pure-Go Postgres/MySQL/SQLite
  drivers; default `CGO_ENABLED=0` for a static binary. If a real app needs
  cgo, add a documented escape hatch rather than bloating every image.
- **Build-time env:** Vite may read `VITE_*` at build time; follows the PHP
  rule (implemented Phase 2): only non-secret build env rendered into a
  temporary `/workspace/.env` and removed before the layer commits, never
  runtime secrets; `NPM_TOKEN` travels only as the optional `npm_token`
  BuildKit secret. Go compiles to `/workspace/app` as uid 1000 and the
  generated runtime stage installs `/usr/local/bin/app` (the build stage
  cannot write `/usr/local/bin` as non-root).
- **Scheduler JSON:** verified on the pinned framework version (`v0.5.0`):
  `schedule:list --json` prints an array of objects with `expression`,
  `command`, `description`, `next_due_date`, `timezone`, `has_mutex`,
  `repeat_seconds`, `environments`, and `on_one_server`; the parser extracts
  `expression` values (tolerating warning prefixes) and falls back to the
  text-table/plain-row parser used for PHP. Sub-minute tasks (`EveryTenSeconds`)
  keep the process alive and cannot wake a sleeping environment via 5-field
  cron.
- **`APP_KEY`:** Laravel Go uses `./app key:generate --show`; ensure the
  generic auto-APP_KEY path and missing-APP_KEY preflight work for
  `laravel-go` (do not assume PHP-only code paths).
- **Queue restart:** workers run the binary they started with; Stratus runs
  `queue:restart` as a best-effort one-shot Job after deploy/rollback (Go:
  `/usr/local/bin/app queue:restart`; PHP: `php artisan queue:restart`) so
  workers exit after the current job when `CACHE_STORE` is shared, and keeps
  the 90s grace. Go workers also roll with the Queue Deployment image.
- **Go queue key layout:** `go.laravel.com/queue/redisqueue` stores job IDs in
  `queues:{name}` plus `:delayed`/`:reserved`/`:payloads`/`:attempts`/`:notify`
  companion keys; do not push raw payloads to `queues:{name}` for Go. Retry
  through the app binary (`queue:retry <job_id>`) so database/Redis/SQS
  dispatch and failed-row deletion stay in the framework, and purge deletes
  the companion keys too.
- **Reverb:** built-in `reverb:start` is single-process; managed Reverb CR
  remains per-environment/sticky-routed. Shared presence stays upstream-
  blocked. The Go server reads `REVERB_APP_*`, `REVERB_SERVER_*`, and
  `REVERB_APP_ALLOWED_ORIGINS`; the app broadcaster reads
  `BROADCAST_CONNECTION=reverb` + `REVERB_HOST`/`PORT`/`SCHEME`. In local dev
  where public ws hosts are not pod-resolvable, start the control plane with
  `STRATUS_REVERB_INTERNAL_HOST=stratus-gateway.default.svc.cluster.local`
  (also added to the CR hosts) so server-side publishes reach the gateway.
  Private/presence channels authorize at `POST /broadcasting/auth` (CSRF
  protected for browsers; same-origin `Sec-Fetch-Site` passes).
- **Beta churn:** pin to a tested framework version per release; record
  breaking changes from the upstream changelog in release notes and fixture
  bump loops.

## 7. Guardrails

- Keep the control plane runtime-agnostic: runtime-specific behavior belongs
  in `packages/runtime-specs/`, base images, and generated runtime
  containers — not forks in API handlers or operator resources.
- Builds and commands run only in isolated Jobs with build isolation, egress
  policy, admission image policy, and secret hygiene intact.
- Do not require any Laravel Cloud-only package or service; standard
  Laravel Go `go.laravel.com` contracts and env names are the compatibility
  target.
- Update `docs/30`, `docs/31`, `docs/08`, release notes, and loop records
  whenever a phase ships; keep v0.1–v0.3 compatibility wording intact.
