# Roadmap

> Status-driven, not date-driven. Each item links to the loop that shipped it
> where applicable. Blocked items need a decision, credentials, or hardware.

## v0.1 — Laravel Rust, self-hosted (current)

Shipped and verified:

- Control plane, operator, gateway, resource manager, CLI, MCP, dashboard.
- Zero-downtime deploys, rollback/retry/cancel/restart, canaries, previews.
- Managed Postgres/MySQL/Valkey/queues/buckets/Reverb, backups/restores.
- Domains/TLS (local CA + ACME chart issuer), routes, auth, cache, rate limits.
- Audit + webhooks, usage/quotas/alerts/digests, retention.
- Agent-first: scopes, budgets, pins, approvals, usage/cost, MCP profiles,
  remote MCP, fleet resources/prompts, signed no-login links.
- Multi-cluster routing, per-cluster gateways, local-image install smoke test.

Still needed for v0.1 launch: a real host + domain, DNS-01 with real
credentials, a fresh-host acceptance run (published multi-arch images, OCI
chart publishing, and keyless cosign signing shipped in loops 826/827), and
fresh-install remote MCP deployment plus end-to-end agent-first verification.
The form-first UI redesign was owner-approved for v0.1 on 2026-12-18 (loops
846-847). See `docs/23-launch-checklist.md`.

## v0.2 — ship it to a stranger

- ~~Publish multi-arch images (ghcr or self-hosted Zot) and pin digests.~~
  Done (loop 826 GHCR multi-arch images + digest pinning docs; loop 827 OCI
  chart publishing and keyless cosign signing/verification).
- Zot/BuildKit in the install path (no local binary loading).
- Upgrade guide rehearsal from v0.1 to v0.2 on a second host.
- HA: extra nodes, a Postgres HA operator, control-plane replicas behind a
  service, operator leader election, gateway replicas.
- Backups for the control-plane Postgres + sealing key as a documented drill.
- Per-application webhook URLs for approvals (per-delivery retry UI shipped
  in loop 735).
- ~~Environment-level compute attribution (today API requests only).~~ Done
  (loop 772: per-environment compute replica-seconds + environment-scoped API
  requests, unattributed boundary, API/CSV/CLI/MCP/dashboard).

## v0.3 — second runtime and scale

- PHP/Laravel runtime spec + image (Octane, Horizon, scheduler) — plan in
  `docs/37-laravel-php-runtime-plan.md` (Phase 0 runtime abstraction loop 780,
  Phase 1 base image matrix + local build/load loop 782, Phase 2 build
  plan/Dockerfile with build `.env` + BuildKit secrets loop 783, Phase 3
  runtime `php-entrypoint` `.env`/worker sizing/log forwarding/graceful drain
  loop 784, Phase 4 `PHP_VERSION` base-image selection, PHP probe defaults
  and `DB_*`/`REDIS_*` resource aliases loop 785, Phase 5 deploy lifecycle
  fixture + live migrate/`/up`/aliases/config-cache/logs/zero-downtime
  redeploy+rollback/scale-to-zero wake + gateway wake race fix loop 786,
  Phase 6 PHP `schedule:run`/`schedule:list` defaults, `queue:work
  --queue=<name>` default, worker sizing/90s grace loop 787, Phase 7
  `PHP_RUNTIME=octane` FrankenPHP base variant, Octane start/worker
  sizing+override, live fixture verify/scale-to-zero wake loop 788, Phase 8
  per-runtime doctor rules + effective runtime summary on API/dashboard/CLI/
  MCP loop 789, Phase 9 git-built fixture E2E + preview branch DB aliases/
  refresh/drop + queue/scheduler + scale-to-zero wake loop 790, deploy-time
  `schedule:list` wake capture + sleeping-env scheduled wake loop 791,
  wake-time observability on environment status/dashboard/CLI loop 792,
  next scheduled wake timestamp loop 793, managed Reverb fixture injection +
  `php artisan reverb:start` + gateway WebSocket routing/fan-out loops 794/795,
  monorepo `root_directory` + negative doctor fixtures + private
  Composer/npm build secrets loops 796-799, stock Laravel 13 + Octane +
  preview + Horizon fixture acceptance loops 800-805, managed-cache queue
  routing loop 806, PHP 8.6 default + live stock/Octane fixtures loops
  808/809, gateway `waking` fix + 5s scale-to-zero wake loop 810, doctor
  image-provenance fix for git-built envs loop 811, Composer-only and
  script/lockfile-aware Node build steps loops 812/813, missing-`APP_KEY`
  422 deploy preflight loops 814/815 honoring `envFrom` secrets and pending
  staged env changes).
- Runtime catalog and per-runtime doctor rules.
- ~~Fleet load test (many tokens, concurrent requests, approval storms,
  budget exhaustion) and capacity guidance.~~ Done (loop 763:
  `scripts/fleet-rehearsal.py`, capacity notes in docs/14; loop 764:
  `scripts/capacity-plan.py` + `docs/35-capacity-plan.md` for per-cluster
  apps/environments/previews sizing).
- Cost model refinements (compute/storage/request pricing, invoices optional).
- Audit/usage export to customer buckets at scale; retention tiers.

## v1.0 — stable contracts

- Stable JSON:API/OpenAPI/CLI/MCP surfaces with a deprecation policy.
- Chart/images versioned together; last two minors upgradable.
- Documented SLOs for control plane and edge.
- Security review: cosign/SBOM attached, threat model updated.
- Billing/invoices integrated if the product requires them (optional today).
- Multi-region story (registered clusters + per-cluster edges) documented.

## Explicitly out of scope

- A Stratus-owned LLM agent (deploy doctor, incident bot, background reasoner).
- Running tenant code on the control plane.
- A hosted SaaS operated by the project.
- Non-Kubernetes targets in v1.0 (design may allow later).

## How items get picked

1. A blocked v0.1 item that unblocks a real install (images/host/DNS).
2. A correctness/security gap in the agent surface.
3. Operator ergonomics (inbox, deliveries, usage UI).
4. New runtimes normally wait for a stranger's install of the prior path;
   owner enabled Laravel PHP development ahead of that install on 2026-12-16
   (ADR-0011), starting with `docs/37-laravel-php-runtime-plan.md`. Other new
   runtimes still wait.
