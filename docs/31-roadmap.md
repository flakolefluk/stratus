# Roadmap

> Status-driven, not date-driven. Each item links to the loop that shipped it
> where applicable. Blocked items need a decision, credentials, or hardware.
> Last refreshed at loop 898 (2026-12-23) after the published v0.5.0
> release and acceptance host upgrade.

## v0.1 — Laravel Rust, self-hosted (released 2026-12-22)

**Stratus v0.1.0** was tagged and published on 2026-12-22 from `82a0acf`
(annotated tag `v0.1.0`, Release workflow green, GitHub Release with release
manifest/checksums/bundle, keyless-verified signed multi-arch images and OCI
chart). The downloaded bundle passed `scripts/verify-release.py`; GHCR `0.1.0`
digests match the manifest; `make ghcr-rehearsal` passed against the release
chart/images; and the published v0.1.0 → v0.2 upgrade rehearsal passed on kind
(loop 862). See `docs/18-release-notes.md`.

Shipped and verified:

- Control plane, operator, gateway, resource manager, CLI, MCP, dashboard.
- Zero-downtime deploys, rollback/retry/cancel/restart, canaries, previews
  (native GitHub PR preview builds, deploy-on-push, automatic webhooks, PR
  comments, database branches).
- Managed Postgres/MySQL/Valkey/queues/buckets/Reverb, backups/restores,
  metrics sidecars.
- Domains/TLS (local CA + ACME chart issuer), routes, auth, cache, rate limits.
- Audit + webhooks, usage/quotas/alerts/digests, retention, environment-level
  compute attribution.
- Agent-first: scopes, budgets, pins, approvals, usage/cost, MCP profiles,
  remote MCP, fleet resources/prompts, signed no-login links, chart-managed
  MCP at console `/mcp`.
- Multi-cluster routing, per-cluster gateways, local-image install smoke test.
- Real-host acceptance on a Hetzner CX23 VPS: one-command k3s install, public
  Let's Encrypt TLS, Siren production with managed resources, backups/restore,
  previews and PR comments, BuildKit cache reuse, remote MCP, agent approvals,
  live build logs, doctor 0 blockers / 0 warnings (loops 855-861).
- Supply chain: multi-arch runtime/base images, keyless cosign signatures,
  CycloneDX SBOM attestations, Trivy vulnerability gate, signed OCI chart,
  digest-pinned release manifest/bundle and offline verifier (loops 826-840,
  849, 851).
- Form-first UI redesign, owner-approved for v0.1 on 2026-12-18 (loops
  846-847).

Optional follow-ups (not release blockers): public DNS-01 on an owner domain
(needs domain + DNS credentials), and re-installing the Hetzner acceptance
host from the published v0.1.0/v0.2.0 digests (it still runs the verified
pre-release acceptance build). Fresh-host PHP validation was completed in loop
868 (with findings tracked under v0.3). See
`docs/23-launch-checklist.md` and `docs/07-m1-cluster-validation.md`.

## v0.2 — ship it to a stranger

- ~~Publish multi-arch images (ghcr or self-hosted Zot) and pin digests.~~
  Done (loop 826 GHCR multi-arch images + digest pinning docs; loop 827 OCI
  chart publishing and keyless cosign signing/verification; loop 849 native
  amd64/arm64 runners + GHCR build cache; loop 843 manifest-driven base-image
  digest pinning).
- ~~Zot/BuildKit in the install path (no local binary loading).~~ Done (loops
  737-738 chart-bundled Zot registry + rootless BuildKit verified in the
  local-image install with `STRATUS_INSTALL_REGISTRY=1`/
  `STRATUS_INSTALL_BUILDKIT=1`; loop 844 external-registry/BuildKit modes and
  installer wiring).
- ~~Upgrade guide rehearsal: published v0.1.0 → v0.2.~~ Done on kind (loop
  862: signed chart/images, backup/restore, no-op and pending-migration phases
  + rollback) and on a temporary real Hetzner host (loop 865:
  `scripts/rehearse-upgrade-host.sh`, published v0.1.0 chart/images → repo
  0.2.0 chart + main images, bundled CNPG/Valkey, same phases + rollback).
- ~~HA: extra nodes, Postgres HA operator, operator leader election.~~ Done
  (loop 866: Lease-based operator leader election with graceful shutdown and
  chart RBAC/env; `postgres.instances=3` CNPG; control-plane schedule
  single-runner locks; validated on a 3-node embedded-etcd k3s cluster with
  CNPG 3 instances, operator/Postgres/node failure drills, PDBs and topology
  spread; CNPG operator scaled to 2 replicas). Bundled Valkey remains a single
  replica and Reverb presence stays pinned to one pod.
- ~~Backups for the control-plane Postgres + sealing key as a documented
  drill.~~ Done (loop 761 `scripts/backup-control-plane.sh` backup/restore
  live drill; loop 767 break-glass admin recovery + sealing key rotation;
  procedure in `docs/36-operations-runbook.md`).
- ~~Per-application webhook URLs for approvals (per-delivery retry UI shipped
  in loop 735).~~ Done (loop 736 application approval webhook URL + sealed
  secret across API/CLI/dashboard/MCP; loop 739 Terraform fields).
- ~~Environment-level compute attribution (today API requests only).~~ Done
  (loop 772: per-environment compute replica-seconds + environment-scoped API
  requests, unattributed boundary, API/CSV/CLI/MCP/dashboard).

**Release status:** **`v0.2.0` released 2026-12-22** (annotated tag `v0.2.0`
on `9157f9d2`, Release workflow `51055278907` success, GitHub Release with 7
assets; bundle verified offline, GHCR digests match the manifest, and
`make ghcr-rehearsal` passed). Includes `cefcf63`/`0daff6d` release prep and
the HA/leader-election commit `8a0053a`; upgrade rehearsals (kind + real host)
and multi-node/HA validation passed.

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
  staged env changes, PHP runtime docs surfaces refresh loop 816, PHP 8.5
  fixture regressions loops 817/819, Reverb repo-fact doctor proof loop 820,
  custom-domain TLS/HTTPS routing and `forceHttps` loops 821/822). Shipped and
  verified on kind; fresh-host PHP validation rides the v0.2 acceptance pass.
- ~~Runtime catalog and per-runtime doctor rules.~~ Done (`packages/runtime-specs/`
  for Laravel Rust + Laravel PHP; per-runtime doctor rules and effective runtime
  summary in loop 789; PHP negative fixtures in loop 797).
- ~~Fleet load test (many tokens, concurrent requests, approval storms,
  budget exhaustion) and capacity guidance.~~ Done (loop 763:
  `scripts/fleet-rehearsal.py`, capacity notes in docs/14; loop 764:
  `scripts/capacity-plan.py` + `docs/35-capacity-plan.md` for per-cluster
  apps/environments/previews sizing).
- ~~Fresh-host PHP/Laravel acceptance on published v0.2.0.~~ Done loop 868
  on a temporary Hetzner cpx32 host: keyless chart/image verification, public
  Let's Encrypt TLS, managed Postgres/Valkey + Horizon, scheduler, FPM +
  Octane zero-downtime deploys, rollback, scale-to-zero wake (11.82s), preview
  + DB branch refresh/delete, Reverb env injection, logs/usage. Its three
  findings were fixed in loop 869: quote build-time `.env` values;
  failed-jobs exec container + `pods/exec` RBAC on Kubernetes 1.37;
  `helm --wait` build-cache PVC as a pre-install hook. `docs/30` statuses
  refreshed.
- ~~Cost model refinements (compute/storage/request pricing, invoices optional).~~
  Done loop 870: compute, scheduler, queue, database, cache, and request
  pricing in micro-USD across usage totals, environments, dashboard, CLI, and
  CSV; invoices remain optional/out of scope.
- ~~Audit/usage export to customer buckets at scale; retention tiers.~~ Done
  loop 870: per-organization usage + audit exports with batched audit reads
  and S3 multipart uploads; `standard`/`extended`/`compliance` retention tiers
  plus audit/usage overrides with tier-aware pruning.
- ~~v0.3 release prep and release.~~ Done loop 871: version bump, release
  notes/CHANGELOG, CI `51098346272` green, annotated tag `v0.3.0` on
  `43803db8`, Release workflow `51100214893` success, bundle verified, GHCR
  digests match, acceptance host upgraded from v0.2.0 with data preserved.

**Release status:** **`v0.3.0` released 2026-12-22** (annotated tag `v0.3.0`
on `43803db8`, Release workflow `51100214893` success, GitHub Release with 7
assets; bundle verified offline, GHCR digests match; acceptance host upgraded
to revision 16 with data preserved).

## v0.4 — Laravel Go runtime (released 2026-12-22)

**Goal:** add Laravel Go (`go.laravel.com`, Go 1.27+) as the third supported
runtime with the same Stratus contract as Laravel Rust/PHP: isolated build,
`/up` health, migrations, zero-downtime deploy/rollback, queue workers,
scheduler, managed Postgres/Valkey, previews, scale-to-zero, managed Reverb,
logs/usage, doctor, API/CLI/MCP/dashboard, and a fresh-host acceptance.

- **Plan:** `docs/39-laravel-go-runtime-plan.md` (Phases 0–11 shipped);
  decision: `docs/adr/0013-laravel-go-runtime-order.md`.
- **Shipped:** Phase 0 runtime abstraction/spec/detection/validation/surfaces
  (loop 873); Phase 1 Go 1.27 + Node 26 base image `deploy/images/go` +
  workflow/SBOM/signing + manifest `go` pin (loop 874); Phase 2 multi-stage
  build plan/generated Dockerfile with Go/npm caches, Vite build `.env`, and
  `npm_token` secret (loop 875); Phase 3 deploy lifecycle wiring (`migrate
  --force`, runtime env defaults, `APP_KEY` generation/422 preflight, resource
  aliases; loop 876); Phase 4 committed fixture + live build/deploy/rollback/
  scale-to-zero (loop 877); Phase 5 queues/workers, `queue:restart`, failed-job
  list/retry (loop 878); Phase 6 scheduler + `schedule:list --json` wake
  capture (loop 879); Phase 7 doctor rules + `go_version` runtime summary
  (loop 880); Phase 8 previews + database branches (loop 881); Phase 9 managed
  Reverb + WebSockets (loop 882); Phase 10 stock Laravel Go starter fixture +
  full kind acceptance (loop 883) and temporary Hetzner fresh-host acceptance
  on main images with public Let's Encrypt TLS, queue/scheduler/preview branch
  DB copy+refresh+drop, redeploy/rollback, scale-to-zero wake 11.79s, Reverb
  attach, doctor 0 blockers (loop 885). CI remediation + Go fixture `x/net
  v0.64.0` CVE fix (loop 884); staged runtime-default removal fix (loop 886).
  Phase 11 docs/version bump/release notes/upgrade notes/CHANGELOG/release
  tests prepared (loop 887). Post-release follow-ups: build-cache PVC
  lifecycle fix (loop 889), published v0.4.0 from-scratch fresh-host
  acceptance (loop 890), and provider-specific external DB/cache presets
  (loop 891).
- **Release status:** **`v0.4.0` released 2026-12-22** (annotated tag `v0.4.0`
  on `d1753a01`, Release workflow `51160932887` success, GitHub Release with
  7 assets; bundle verified offline, GHCR digests match, and `stratus-acceptance`
  upgraded from v0.3.0 to revision 18 with data preserved). No new
  control-plane migrations or CRD changes from v0.3.0.
- **Out of scope:** shared Reverb presence across replicas (upstream-blocked),
  Node/Python/Ruby runtimes, Laravel Cloud-only services.

## v0.5 — External managed providers and validation fixes (released 2026-12-23)

**Goal:** attach existing managed databases/caches with provider presets and
close post-v0.4 validation feedback without changing runtime contracts.

- **Shipped:** external DB/cache provider presets (`crates/domain/src/external.rs`,
  CRD `spec.externalProvider`, API/OpenAPI/CLI `--provider`/MCP, Terraform
  `external_provider`, dashboard selectors/detail pages; 8 database + 6 cache
  presets with engine validation and TLS defaults; loops 891/893/894/896);
  build-cache PVC lifecycle fix (loop 889); Images digest retry/validation
  helper (loop 892); Siren validation feedback — rate-limit ceiling docs/UX,
  prebuilt deploy `warnings` (API/CLI/doctor), cert-manager Certificate +
  target Secret cleanup on environment/preview/app deletion, and external SQS
  queue worker docs (loop 897); regenerated Rust API client for
  `DeployAccepted.warnings` (loop 897).
- **Release status:** **`v0.5.0` released 2026-12-23** (annotated tag `v0.5.0`
  on `6204cbca`, Release workflow `51389866324` success, GitHub Release with
  7 assets; bundle verified offline, GHCR digests match, keyless release
  signatures and SBOM attestation verified, and `stratus-acceptance` upgraded
  from v0.4.0 to chart `0.5.0` revision 19 with data preserved). No new
  control-plane migrations; additive `spec.externalProvider` CRD field.
- **Out of scope:** shared Reverb presence across replicas (upstream-blocked),
  dedicated MySQL operator, Node/Python/Ruby runtimes, Laravel Cloud-only
  services.

## v1.0 — stable contracts

- Stable JSON:API/OpenAPI/CLI/MCP surfaces with a deprecation policy.
- Chart/images versioned together; last two minors upgradable. (v0.1.0 is the
  first release; upgrade rehearsals pass on kind and on a real host.)
- Documented SLOs for control plane and edge.
- Security review: cosign/SBOM attached, threat model updated (supply-chain
  signing/SBOM attestations, vulnerability gate, threat model, and security
  checklist shipped in loops 694, 829, 840).
- Billing/invoices integrated if the product requires them (optional today).
- Multi-region story (registered clusters + per-cluster edges) documented.
- Remaining blocked validation: shared Reverb presence across nodes (upstream
  Redis-backed presence), real-cloud metadata denial, and public DNS-01
  against a real provider. Multi-node/HA with CNPG Postgres and operator
  leader election is validated (loop 866).

## Explicitly out of scope

- A Stratus-owned LLM agent (deploy doctor, incident bot, background reasoner).
- Running tenant code on the control plane.
- A hosted SaaS operated by the project.
- Non-Kubernetes targets in v1.0 (design may allow later).

## How items get picked

1. A blocked v0.1/v0.2 item that unblocks a real install (owner release
   approval, domain/DNS).
2. A correctness/security gap in the agent surface.
3. Operator ergonomics (inbox, deliveries, usage UI).
4. New runtimes normally wait for a stranger's install of the prior path;
   owner enabled Laravel PHP development ahead of that install on 2026-12-16
   (ADR-0011), starting with `docs/37-laravel-php-runtime-plan.md`. Other new
   runtimes still wait.
