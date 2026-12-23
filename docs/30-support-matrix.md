# Support matrix

> What works today, what is planned, and what is intentionally out of scope.
> v0.1 shipped Laravel Rust only; v0.3 added PHP/Laravel, v0.4 added
> Laravel Go, and v0.5 adds external provider presets and validation fixes.
> This table prevents accidental promises to other runtimes.

## Runtimes

| Runtime | Build | Deploy | Scale-to-zero | Managed resources | Previews | Status |
| --- | --- | --- | --- | --- | --- | --- |
| Laravel Rust | yes | yes | yes | yes | yes | v0.1 supported |
| PHP/Laravel | yes (Phase 2; in-cluster git Job verified loop 790; private Composer/npm BuildKit secrets loops 798/799; PHP 8.6 default loop 808; PHP 8.5 stock fixture regressions FPM loop 817 / Octane loop 819; Composer-only/lockfile-less Node gating loops 812/813; fresh-host acceptance on published v0.2.0 loop 868) | yes (Phase 9: `php artisan migrate --force`, `/up` probes, env aliases, `schedule:run`/`schedule:list`, `queue:work --queue=<name>`, Horizon, worker sizing, `PHP_RUNTIME=octane` FrankenPHP base variant with Octane start/worker override; Octane fixture live on the PHP 8.6 default loop 809; missing-`APP_KEY` 422 deploy preflight loop 814, extended to organization/resource `envFrom` secrets and pending staged env loop 815) | yes (live fixture wake 12.11s, loop 790; deploy-time `schedule:list` wake capture + sleeping-env wake at due cron verified loop 791; captured wake times/count + computed next wake timestamp exposed on status API/dashboard/CLI loops 792/793; gateway `waking` fix rolled into the dev image with 5s scale-to-zero wake proven on FPM/Octane loop 810) | yes (URL + `DB_*`/`REDIS_*`/`REVERB_*`/`PUSHER_*` aliases; managed Reverb `php artisan reverb:start` + gateway WebSocket routing and publish fan-out loops 794/795) | yes (branch DB copy/refresh/drop, isolated branch build, resource env secret resolution; loop 790; stock Laravel preview flow loop 802) | yes in v0.3.0 (`docs/37-laravel-php-runtime-plan.md`, ADR-0011; Phase 0 runtime abstraction loop 780, Phase 1 `deploy/images/php` 8.5/8.6 images + `scripts/build-php-image.sh` + `STRATUS_BUILD_BASE_IMAGE_PHP` loop 782, Phase 2 build plan/Dockerfile with temp `.env`, BuildKit secrets, runtime config-cache decision loop 783, Phase 3 `php-entrypoint` `.env`/worker sizing/log forwarding/graceful drain + `STOPSIGNAL SIGTERM` loop 784, Phase 4 `PHP_VERSION` base-image selection + 422 guard, PHP probe defaults, managed/external/preview `DB_*`/`REDIS_*` aliases loop 785, Phase 5 deploy lifecycle fixture + live migrate/`/up`/aliases/config-cache/logs/zero-downtime redeploy+rollback/scale-to-zero wake loop 786, Phase 6 runtime commands + queue worker defaults/sizing/grace loop 787, Phase 7 `PHP_RUNTIME=octane` + FrankenPHP/Caddy Octane variant + Octane workers/override loop 788, Phase 8 doctor rules + runtime summary loop 789, Phase 9 fixture E2E + preview branch DB + scale-to-zero/queue/scheduler live loop 790; PHP 8.6 default + live stock Laravel 13 fixture loop 808; Octane fixture live on PHP 8.6 default loop 809; gateway `waking` image rebuild + 5s wake proof loop 810; doctor image-provenance prebuilt warning resolved for git-built environments loop 811; PHP build plan gates Node steps on `package.json`, lockfile, and `scripts.build` loops 812/813; PHP missing-`APP_KEY` doctor/deploy preflight loops 814/815, honoring organization and attached-resource `envFrom` secrets plus pending staged env changes) |
| Node/Next | planned | planned | planned | yes | planned | later (not scheduled) |
| Python | planned | planned | planned | yes | planned | later |
| Laravel Go | yes (Phase 4 committed fixture `deploy/images/go/fixtures/laravel-go-app` built in-cluster from git loop 877; Phase 5 queue jobs + failed-job retry live on managed Postgres/Valkey loop 878; Phase 2 multi-stage generated Dockerfile: Go/npm cache mounts, `npm_token` BuildKit secret, non-secret temporary Vite build `.env`, gated npm ci/build, `CGO_ENABLED=0 go build -o app .`, runtime copies binary/public/storage; Phase 1 Go 1.27 + Node 26 base image `deploy/images/go`, `scripts/build-go-image.sh`, Images `go-base`, release-manifest `go` pin) | yes (Phase 3/4: `/usr/local/bin/app migrate --force`, `/up` probes, runtime env defaults `APP_BASE_PATH`/`SERVER_*`/`APP_ENV`/`APP_DEBUG`, auto `APP_KEY` + missing-`APP_KEY` 422 deploy/doctor preflight, resource `DATABASE_URL`/`REDIS_URL`/`DB_*`/`REDIS_*` aliases, queue/schedule commands, doctor summary; fixture live migrate + HTTP/HTTPS `/up` + `/fixture` loop 877; `/usr/local/bin/app queue:work --queue=<name>`, worker sizing/90s grace, deploy/rollback `queue:restart`, failed-jobs list/retry via app-pod `queue:retry`, depth/purge loop 878; Phase 6 `schedule:run` CronJob, `schedule:list --json` wake capture, sleeping-env wake + scheduled heartbeat live loop 879; Phase 7 Go doctor rules, `GO_VERSION` resolution/422, `go_version` runtime summary loop 880) | yes (fixture scale-to-zero wake at due captured UTC cron, live loop 879; deploy/rollback zero-downtime loop 877; idle sleep wake 13s loop 877) | yes (URL + `DB_*`/`REDIS_*`/`REVERB_*`/`PUSHER_*`/`VITE_REVERB_*` aliases; managed Reverb `/usr/local/bin/app reverb:start` + gateway WebSocket routing/public+private subscribe/ping-pong and app-side publish fan-out loop 882) | yes (branch DB copy/refresh/drop, isolated branch build, inherited preview secrets/APP_KEY, runtime-aware Go `DB_CONNECTION` empty, signed webhook flow; loop 881) | yes in v0.4.0 (`docs/39-laravel-go-runtime-plan.md`, ADR-0013; Phase 0 runtime surfaces loop 873; Phase 1 Go 1.27 + Node 26 base image `deploy/images/go`, `go:1.27-trixie`, Images `go-base`, release-manifest `go` pin loop 874; Phase 2 build plan/Dockerfile loop 875; Phase 3 deploy lifecycle wiring loop 876; Phase 4 committed fixture + live build/deploy/rollback/scale-to-zero loop 877; Phase 5 queues/workers + failed-job retry loop 878; Phase 6 scheduler + wake capture loop 879; Phase 7 doctor rules + runtime summary loop 880; Phase 8 previews and database branches loop 881; Phase 9 managed Reverb + WebSockets loop 882; Phase 10 stock starter fixture `deploy/images/go/fixtures/stock-go` (Inertia React + Vite Plus frontend build, frontend assets, queue/scheduler/preview/rollback/wake/doctor 0 blockers) loop 883; fresh-host acceptance on main images loop 885; staged runtime-default removal fix loop 886; v0.4.0 release prepared loop 887 and released loop 888 (tag `v0.4.0` on `d1753a01`, Release workflow `51160932887`, acceptance host revision 18)) |
| Ruby | planned | planned | planned | yes | planned | later |

The gateway/operator/resource layers are runtime-agnostic; runtime specs define
build commands, ports, health checks, and env injection.

## Platform features (all runtimes unless noted)

| Area | Status | Notes |
| --- | --- | --- |
| Zero-downtime deploy/rollback/retry/cancel/restart | done | one active deployment per env |
| Staged config, sealed snapshots, doctor | done | per-runtime doctor dispatch (Rust rules unchanged; PHP Phase 8 rules for Octane/worker validation, prebuilt deploy command, composer/package lockfiles, PHP constraints, base extensions, Octane/Reverb packages, queue/schedule guidance, plus effective runtime summary on API/dashboard/CLI/MCP, loop 789; negative doctor fixtures + explicit fixes verified live, loop 797; image-provenance prebuilt warning resolved from deployment digest for git-built environments, loop 811; Laravel Go initial rules and runtime summary, loop 873; Go deploy lifecycle env defaults, `APP_KEY` preflight, and resource aliases, loop 876; Go Phase 7 doctor rules for `GO_VERSION`/go.mod version, go.laravel.com dependency, go.sum/package-lock, memory scheduler locks, negative fixtures, and `go_version` runtime summary, loop 880) |
| Environments, replicas, autoscale, awake windows, pause/maintenance | done | |
| Previews + DB branching | done | GitHub/GitLab/Bitbucket webhooks |
| Postgres (CNPG), MySQL, Valkey, queues, buckets, Reverb | done | CNPG/MySQL install paths verified |
| External SQS queues | done | `queue-create --backend sqs --queue-url ... --region ... [--endpoint ...] --access-key-id ... --secret-access-key ...` (or API/MCP equivalent) attaches workers to an existing SQS queue without provisioning; operator injects `SQS_QUEUE_URL`, `SQS_REGION`, `QUEUE_BACKEND=sqs`, `AWS_ACCESS_KEY_ID`, `AWS_SECRET_ACCESS_KEY` from `<queue>-sqs`; depth/scale hints use SQS `GetQueueAttributes` |
| Backups/restore/verify/clone/schedules, PITR, read replicas | done | |
| Domains, TLS (local CA/ACME), HTTP/3? | done (no HTTP/3) | ACME chart issuer |
| Routes, auth, rate limits, cache, gzip, security headers | done | gateway global per-host/client limit (`gateway.rateLimit.rps`/`burst`) is a ceiling; per-environment limits only tighten it |
| Metrics, logs, route traffic, wake history | done | Prometheus endpoint |
| Capacity planning for apps/environments/previews | done | `scripts/capacity-plan.py`, `docs/35` |
| Audit, audit webhooks, retention | done | integrity checkpoints |
| Usage, quotas, alerts, digests, CSV | done | |
| Clients: API/CLI/MCP | done | remote MCP + profiles |
| Agent fleet: scopes, budgets, pins, approvals, usage, webhooks | done | ADR-0010 |
| Multi-cluster routing + per-cluster gateways | done | managed resources local-only |
| Published multi-arch images / cold install | done | GHCR images loop 826, OCI chart + keyless cosign loop 827; v0.1.0/v0.2.0/v0.3.0 releases and real-host cold installs loops 855/868; Laravel Go fresh-host acceptance on main images loop 885; published v0.4.0 from-scratch fresh-host acceptance loop 890; published v0.5.0 release loop 898 (acceptance host revision 19 with data preserved) |
| Zot/BuildKit in install path | done | bundled Zot + rootless BuildKit default (loops 737-738), external modes (loop 844) |
| External DB/cache providers | done | provider presets `generic`/`aws-rds`/`aws-aurora`/`neon`/`planetscale`/`azure-flexible-server`/`gcp-cloud-sql`/`digitalocean` and `generic`/`aws-elasticache`/`upstash`/`azure-redis`/`gcp-memorystore`/`digitalocean` with TLS validation/defaults and `spec.externalProvider` (loops 891/893/894) |
| Keyless cosign | done | Images workflow signs/verifies images + chart with GitHub OIDC and attaches/verifies SBOM attestations; `scripts/cosign-release.sh verify|verify-sbom` (loops 827/829) |
| Multi-node HA | done | 3-node embedded-etcd k3s + CNPG 3 instances + operator leader election + failure drills (loop 866) |
| DNS-01 real provider | blocked | chart support shipped; live proof needs domain + DNS credentials |
| Billing/invoices | out of scope v0.1 | usage attribution exists |
| Stratus-owned AI agent | out of scope | external agents only |

## Agent interfaces by runtime

| Interface | v0.1 | Notes |
| --- | --- | --- |
| JSON:API + OpenAPI | done | 363 operations |
| Rust client | done | 243 models / 362 methods |
| TypeScript client | generated | via OpenAPI |
| CLI | done | 307 commands |
| MCP stdio + HTTP | done | 291 tools, 14 static + 14 templated resources, 11 prompts |
| Webhooks | done | retrying, signed, inspectable |
| Terraform provider | Go, plugin protocol | app cluster field shipped |

## Compatibility contracts

- A runtime spec is YAML under `packages/runtime-specs/`; adding a runtime must
  not fork the control plane.
- Environment semantics (env vars, secrets, staged config, probes) are shared.
- Agent security (scopes, gates, approvals, budgets, pins) is shared.
- Anything runtime-specific belongs in the runtime image/spec, not the API.
