# Feature gap inventory — distance to feature complete

> Snapshot at **loop 898 (2026-12-23)**, status-verified against the tree,
> live kind validation, the published `v0.1.0`–`v0.5.0` releases, the
> published-chart upgrade rehearsals (kind + real host), the published v0.4.0
> from-scratch fresh-host acceptance (loop 890), and the 3-node multi-node/HA
> validation.
> `docs/08-current-state.md` is the authoritative handoff and
> `docs/23-launch-checklist.md` is the release gate checklist.
>
> - **Done** — shipped, tested, verified (kind unless noted).
> - **Partial** — works, but a named contract or behavior is missing.
> - **Missing** — no code.
> - **Blocked** — needs something outside this repo (host, domain/DNS,
>   hardware, upstream crate, or owner approval).

## The headline

| Target | Meaning | Remaining surface | Blocker |
|---|---|---|---|
| **v0.1 / M1** | Siren deploys from GitHub to a real VPS | **Released:** `v0.1.0` tagged and published 2026-12-22 (cold install, TLS, Siren, previews, MCP, backups, agent approvals verified live; signed digest-pinned chart/images; kind + second-host v0.1 → v0.2 upgrade rehearsals passed) | none; custom-domain DNS-01 optional |
| **v0.2** | ship it to a stranger | **Released:** `v0.2.0` tagged and published 2026-12-22 (release prep + HA/leader-election commit; kind + real-host upgrade rehearsals and multi-node/HA validation passed; bundle verified, GHCR digests match, `make ghcr-rehearsal` passed) | none |
| **v0.3** | PHP/Laravel preview + agent fleet | **Released:** `v0.3.0` tagged and published 2026-12-22 (tag `v0.3.0` on `43803db8`, Release workflow `51100214893`; PHP/Laravel runtime + fresh-host acceptance/fixes, cost model, audit/usage exports + retention tiers, acceptance host upgraded with data preserved) | none |
| **v0.4** | Laravel Go runtime | **Released:** `v0.4.0` tagged and published 2026-12-22 (tag `v0.4.0` on `d1753a01`, Release workflow `51160932887`; Laravel Go runtime Phases 0–10, fresh-host acceptance loop 885, staged runtime-default fix loop 886, release prep loop 887, acceptance host upgraded to v0.4.0 revision 18 with data preserved) | none |
| **v0.5** | external providers + validation polish | **Released:** `v0.5.0` tagged and published 2026-12-23 (tag `v0.5.0` on `6204cbca`, Release workflow `51389866324`; external DB/cache provider presets, prebuilt deploy warnings, cert cleanup fix, build-cache PVC fix, Images digest retry, SQS docs; acceptance host upgraded from v0.4.0 to revision 19 with data preserved) | none |
| **v1.0** | multi-target parity | shared Reverb presence, real-cloud metadata denial test, real DNS-01 provider proof | upstream crate, real host, DNS creds |

**Real-host status:** Stratus ran the complete v0.1.0 acceptance on a real
Hetzner CX23 VPS (`stratus-acceptance`, `49.12.105.22`) with public Let's
Encrypt TLS, Siren production, managed Postgres/Valkey/queue/Reverb, native
PR preview builds with automatic GitHub webhooks and PR comments, BuildKit
cache reuse (~2 min warm builds), backups/restore, agent approvals/webhooks,
and remote MCP. `v0.1.0` was tagged and published on 2026-12-22 from
`82a0acf` (Release workflow green, GitHub Release with 7 assets, bundle
verified offline, GHCR digests match the manifest, `make ghcr-rehearsal`
passed against the release chart/images), and the published-chart
v0.1.0 → v0.2 upgrade rehearsal passed on kind (loop 862) and on a temporary
real Hetzner host (loop 865: published v0.1.0 chart/images → repository 0.2.0
chart + main images, backup/restore, no-op + pending migration phases and
rollbacks). Multi-node/HA validation passed on a temporary 3-node
embedded-etcd k3s cluster (loop 866: CNPG 3 instances, operator leader
election, Postgres/operator/node failure drills, scheduler single-runner
locks). The acceptance host now runs published v0.5.0 (revision 19, upgraded
from v0.4.0 with data preserved; loop 898). Public DNS-01 on an owner domain remains blocked on domain/DNS
credentials.
Fresh-host PHP/Laravel acceptance on published v0.2.0 passed (loop 868) and
its three findings were fixed (loop 869). Fresh-host Laravel Go acceptance on
main images passed (loop 885; temporary host deleted) and its staged
runtime-default finding was fixed (loop 886). Published v0.4.0 from-scratch
fresh-host acceptance passed (loop 890: keyless chart/images, public Let's
Encrypt TLS, stock Laravel Go build/deploy/queue/scheduler/preview/rollback/
wake; temporary host deleted), and provider-specific external DB/cache presets
shipped with live verification (loop 891).
Everything else in this file is either a bounded follow-up or explicitly blocked.

---

## 1. v0.1 / M1 acceptance gaps

The acceptance clause is "Siren deploys from GitHub to `https://app.example.com`
on a 2 vCPU / 4 GB VPS in < 10 min".

| # | Gap | Status | Evidence / next action |
|---|---|---|---|
| 1 | **Real-host cold install** | **Done** | Loop 855 installed on Hetzner CX23 (`49.12.105.22`) in 82s with published GHCR digests and a public **Let's Encrypt** console certificate via ACME HTTP-01; loops 856-861 verified auth, operator/RBAC, scheduler, cert backfill, backups/restore, Reverb, previews, agent approvals, MCP, live logs, PR previews/comments, deploy-on-push, and BuildKit cache reuse. Details in `docs/07`; `docs/23` gates ticked including the release tag. |
| 2 | **Public TLS + DNS** | **Blocked — domain/DNS** | Internal CA (`stratus-ca`), ACME HTTP-01 on `sslip.io` with Let's Encrypt, and chart-managed cert-manager issuer (ACME with DNS-01 rendering) are verified; public DNS-01 on the owner's domain needs domain + provider credentials. Live probe: custom-domain HTTP→HTTPS, `forceHttps`, apex/`www.` SANs, cert rotation. |
| 3 | **First `v0.1.0` tag / GitHub Release** | **Done** | Tagged and published 2026-12-22 from commit `82a0acf` (annotated `v0.1.0`, Release workflow `50945452319` green, GitHub Release `v0.1.0` with 7 assets). Downloaded bundle verified offline (`verify-release.py`: manifest, `SHA256SUMS`, SBOM 779 components, secret scan clean over 762 files); GHCR `0.1.0` digests match the manifest; `make ghcr-rehearsal` verified the signed chart + five images keyless and installed them pinned by digest. Published-chart v0.1.0 → v0.2 upgrade rehearsal passed on kind (loop 862). |
| 4 | **Fresh-host remote MCP E2E** | **Done** | Chart-managed `stratus/mcp` Deployment/Service at console ingress `/mcp` verified on the Hetzner host (loop 856): initialize, tool catalog, bearer/scope/budget/client-pin, approval flow with human-only decide and single-use retry, usage attribution; profiles read/deploy/admin exercised. |
| 5 | **Real-cluster isolation + cloud metadata denial** | **Blocked — real cloud node** | gVisor/Kata classes, digest-pinned image policy, egress policy on Calico, and RuntimeClass plumbing for build/command/scheduler/app pods are verified on kind. Real cloud metadata endpoint denial must be tested on a cloud node with egress enforcement. |

**Resolved since the loop-530 snapshot:** images published to GHCR on native
amd64/arm64 runners with registry build cache and trixie base images (loops
826, 849, 851); dependency/image vulnerability gate with 24 documented
exceptions (loops 840, 851); legacy runtime and bookworm base GHCR tags retired
by guarded cleanup (loops 841, 850, 852); form-first UI redesigned and
owner-approved for v0.1 (loops 846-847); `v0.1.0` tagged and published with a
verified release bundle and keyless-signed chart/images (loops 861); published
v0.1.0 → v0.2 upgrade rehearsal on kind (loop 862); agent-first interface, remote MCP,
profiles, budgets, approvals, webhook delivery, usage attribution and fleet
tools shipped (loops 634-758); PHP/Laravel runtime preview through Phase 9
(loops 780-819); DR drill on a second cluster with a real registry (loop 774).

---

## 2. Service parity — remaining partials only

The full 22-service table with shipped evidence is in `docs/23` and `docs/38`;
all other services (identity/RBAC, source control, app/env registry, deploy
orchestrator, scheduler, secrets, object storage, queue, Valkey, Postgres,
backup/restore, metering, CLI/SDK/MCP, previews, audit) are Done for their
intended scope.

| Area | Status | What remains |
|---|---|---|
| Build service / isolation | **Partial** | Build Jobs, shared BuildKit cache, rootless BuildKit, gVisor/Kata on the dev node, egress policy, digest-pinned image policy are done. Real-cloud metadata denial and production gVisor/Kata validation need a real host (rides v0.1 #5). |
| Domains/TLS | **Partial** | Internal CA, ACME chart issuer, cert-manager bridge, custom domains, `forceHttps`, apex/`www.` SANs done. Public ACME/DNS-01 against a real provider needs domain + DNS credentials (v0.1 #2). |
| WebSockets (Reverb) | **Partial** | Bundled Reverb (3 replicas for staging-reverb), WS routing, Redis queue/cache, preview/scale-to-zero wake done. Shared presence across replicas needs Redis-backed presence in upstream `laravel-rust-reverb`; today WS is pinned to one pod for presence consistency. |
| MySQL | **Partial** | External MySQL, bundled MySQL provisioning, stats/activity/users/terminate, parameter tuning, `mysqldump` backups/restore/verify/clone/schedules, version selection, Prometheus metrics done. No dedicated MySQL operator; use external managed MySQL for HA. |
| Gateway | **Partial** | Host routing, TLS, wake proxy, blocked path prefixes, body limits, CIDR allowlists, rate limits, cache purges, route telemetry done. WAF/CDN suites are integrate-don't-build (see non-goals). |
| Observability | **Partial** | OTLP tracing, Sentry errors, retained/searchable/exportable logs, S3 sink, Prometheus metrics, alert rules and runbook rehearsals done. No bundled Grafana stack (use external dashboards). |
| Terraform provider | **Partial** | Go provider (ADR-0009) covers organization, org secrets, application (cluster/approval/notification settings), environment, environment variables, managed resources, tokens; import + live acceptance + release script/tag workflow shipped. Release workflow has not been run and registry listing is pending the owner-approved release/tag gate. |

---

## 3. Cross-cutting and supply-chain status

- **Publishing:** `Images` and `Release` build natively on `ubuntu-24.04`
  (amd64) and free public-repo `ubuntu-24.04-arm` (arm64), push per-arch
  digests, merge with `docker buildx imagetools create`, sign keyless, attest
  the SBOM, scan with Trivy and enforce the vulnerability policy, and use
  scoped GHCR build cache tags (`buildcache-*`).
- **Base images:** Debian trixie for base, service, and local Dockerfiles
  (`rust:1.100-trixie`, `php:{8.5,8.6}-{fpm,octane}-trixie`,
  `go:1.27-trixie`), Node 26 default / Node 24 minimum, npm 12.2.3. Trixie removed the bookworm no-fix `zlib1g`,
  `zlib1g-dev`, `libsqlite3-0`, and `libaom3` exceptions.
- **Vulnerability exceptions (24, expire 2027-03-18):** 22 npm-bundled
  `tar@7.5.22` HIGH advisories (npm 12.2.3 requires `^7.5.22`; tar 8.x is
  incompatible and not accepted by npm yet) plus trixie-unfixed `libxml2`
  (`CVE-2026-6653`) and `linux-libc-dev` (`CVE-2026-143060`). Prune when npm
  adopts tar 8.x and Debian publishes fixes.
- **GHCR cleanup:** `scripts/ghcr-legacy-cleanup.py` retires legacy runtime
  `0.1.0`/short-`sha-*` versions (`plan`/`apply --confirm-delete-legacy`) and
  superseded bookworm base tags (`plan-base`/`apply-base
  --confirm-retire-bookworm-base-tags`). Base cleanup only allows versions
  whose every tag is `X.Y[-fpm|-octane]-bookworm` or
  `buildcache-*-bookworm-{amd64,arm64}`; current trixie tags, shared
  buildcache tags, signatures/attestations, untagged and unknown tags stay
  protected. Legacy runtime and bookworm base tags were retired in loops
  841/850/852.
- **Security hardening:** no untrusted code on the control plane; builds run
  in isolated Jobs; signed/attested images; digest-pinned image policy; audit
  checkpoints; sealed snapshots and secret rotation; break-glass procedure.
  Real-cloud isolation/metadata denial remains host-bound.
- **Agent-first (ADR-0010):** external agents use API/CLI/MCP with scoped
  tokens, client/IP pins, per-token/org budgets and rate limits, human-only
  approvals with signed no-login links and single-use retry, audit,
  attribution, retrying signed webhooks, and fleet tools. Stratus does not
  host or embed an LLM agent.

---

## 4. Release-scoped remainder

### v0.2 — Real environment
Done: workers/queues, scale-to-zero, scheduler, Postgres + Valkey, env
precedence, health checks/rollback, hooks/webhooks, previews, mounted key files,
Vault Transit unwrapping, multi-arch images + signed OCI chart, bundled
Zot/BuildKit install path, control-plane Postgres backup/restore + sealing-key
rotation drill, per-application approval webhooks, environment compute
attribution, published v0.1.0 → v0.2 upgrade rehearsals on kind and a real
host, operator leader election + CNPG 3-instance Postgres HA + 3-node
multi-node/HA validation. `v0.2.0` was tagged and published on 2026-12-22
from `9157f9d2` (Release workflow `51055278907` green, GitHub Release with 7
assets, bundle verified offline, GHCR digests match, `make ghcr-rehearsal`
passed).

### v0.3 — Scale and polish
Done: autoscaling, scale-to-zero, managed queues + failed jobs, metrics,
RBAC/tokens/audit, OpenAPI/MCP, email notifications, remote builders,
CycloneDX SBOM + secret scan, keyless cosign signing/attestations, PHP runtime
preview (FPM + Octane, PHP 8.5/8.6, Composer/npm build plans, fixtures), and
fresh-host PHP/Laravel acceptance on published v0.2.0 (loop 868: managed
Postgres/Valkey, Horizon, scheduler, FPM+Octane zero-downtime/rollback,
scale-to-zero wake, previews/DB branches, TLS, Reverb injection).
Fresh-host findings fixed in loop 869 (build `.env` quoting; failed-jobs exec
container + `pods/exec` RBAC; `helm --wait` build-cache hook PVC) and `docs/30`
refreshed. Cost-model refinements and audit/usage export at scale + retention
tiers shipped in loop 870. Remaining before v0.3 release: release prep.

### v0.4 — Laravel Go runtime (released)
Plan: `docs/39-laravel-go-runtime-plan.md`; decision: ADR-0013 (owner enabled
development 2026-12-22). Phases 0–11 shipped: runtime spec/detection/
validation/surfaces; Go 1.27 + Node 26 base image `deploy/images/go` and
release-manifest `go` pin; generated multi-stage build Dockerfile with
Go/npm caches and `npm_token`; deploy lifecycle defaults/APP_KEY/migrate;
committed fixture + live kind build/deploy/rollback/wake; queues/workers and
failed-job retry; scheduler + `schedule:list --json` wake capture; doctor
rules + `go_version` summary; previews/DB branches; managed Reverb/WebSockets;
stock starter fixture + full kind acceptance; temporary Hetzner fresh-host
acceptance on main images (public Let's Encrypt TLS, frontend assets, queue,
scheduler, preview branch DB copy/refresh/drop, redeploy/rollback,
scale-to-zero wake 11.79s, Reverb attach, doctor 0 blockers) with the staged
runtime-default removal fix (loop 886); CI remediation + Go fixture `x/net
v0.64.0`; v0.4.0 version bump/docs/release notes/upgrade notes/CHANGELOG
(loop 887). Released 2026-12-22: tag `v0.4.0` on `d1753a01`, Release workflow
`51160932887`, GitHub Release with 7 assets, bundle verified offline, GHCR
digests match, keyless signatures verified, and `stratus-acceptance` upgraded
to chart `0.4.0` revision 18 with data preserved (loop 888).

### v0.5 — External managed providers and validation fixes (released)
Provider presets for external databases/caches (`aws-rds`, `aws-aurora`,
`neon`, `planetscale`, `azure-flexible-server`, `gcp-cloud-sql`,
`digitalocean`; cache `aws-elasticache`, `upstash`, `azure-redis`,
`gcp-memorystore`, `digitalocean`) with engine/URL validation, TLS defaults,
and `spec.externalProvider` across API/CLI/MCP/CRD/Terraform/dashboard (loops
891/893/894/896); prebuilt image deploy `warnings`; gateway global rate-limit
ceiling documented; cert-manager Certificate + TLS Secret cleanup on
environment/preview/app deletion; build-cache PVC `pre-install,pre-upgrade`
hook; Images digest resolution retry; external SQS worker docs. Released
2026-12-23 (loop 898): tag `v0.5.0` on `6204cbca`, Release workflow
`51389866324`, GitHub Release with 7 assets, bundle/GHCR/signatures verified,
acceptance host upgraded from v0.4.0 to revision 19 with data preserved.

### v1.0 — Multi-target
Done: multi-cluster targets (cluster-aware deploy/commands/secrets/routing,
second cluster, remote edge gateway, TLS sync, health, cross-cluster route
telemetry, ACME chart issuer rendering), bundled MySQL provisioning/metrics/
backups, bundled CNPG Postgres, SAML/OIDC, Terraform provider resources,
signing/scanning supply chain, UI and agent fleet.

Remaining: **shared Reverb presence across nodes**, **real cloud metadata
denial**, **public ACME/DNS-01 provider proof**, and (release-gated) Terraform
provider release workflow/registry listing. Multi-node/HA with CNPG Postgres
and operator leader election is done (loop 866). External RDS/Neon/Aurora and
ElastiCache attach through the generic external database/cache resources;
provider presets (`aws-rds`, `aws-aurora`, `neon`, `planetscale`,
`azure-flexible-server`, `gcp-cloud-sql`, `digitalocean`, `aws-elasticache`,
`upstash`, `azure-redis`, `gcp-memorystore`, `digitalocean`) validate the
engine/URL and apply safe TLS
defaults (`sslmode=require`, `ssl-mode=REQUIRED`, or `rediss://` for Upstash),
persisting `spec.externalProvider`; the Terraform provider and dashboard
forms/detail pages expose the same presets (loop 893). A dedicated MySQL
operator is not built.

---

### Real-host Siren acceptance follow-ups (2026-12-21, loop 856)

- [x] Require API/MCP bearer auth by default in the Helm chart (`STRATUS_AUTH_REQUIRED=true`); a fresh install exposed `/api` and `/mcp` unauthenticated.
- [x] Fix control-plane RBAC (cronjobs, PVC update/patch, pods delete/exec, events/namespaces, networkpolicies) and operator RBAC (HPA, PDB); operator environment reconciliation was failing every 30s on HPA get.
- [x] Auto-generate per-environment `APP_KEY`, inject `APP_URL`/production defaults, and inject preview `APP_URL` in manual API and webhook paths.
- [x] Reconcile abandoned in-flight deployments on control-plane startup, skip pending-approval queued deployments, and clean build Jobs on cancel/TTL.
- [x] Do not create placeholder app/queue pods before a real image exists.
- [x] Show live build logs while building (live Job-log fallback + in-progress empty state).
- [x] Fix gateway certificate namespace (`STRATUS_GATEWAY_NAMESPACE` = release namespace), auto-issue certs for environment/preview/Reverb hosts, and raise certificate issue route timeout to 2m.
- [x] Fix bundled registry NodePort (30500) + node-IP containerd mirror in chart/installer.
- [x] Fix Reverb env host/scheme/port and add local-dev internal gateway host override.
- [x] Fix Laravel Rust default queue worker command and staged-resource injection into deploy-command Jobs.
- [x] Build pull-request branches natively on GitHub webhooks (opened/reopened/synchronize/ready_for_review), publish the built image to the Preview CR, run deploy/readiness checks, keep live build logs/status in deployment history, cancel/delete in-flight builds when superseded or when the PR closes, and keep the old preview image serving during a rebuild. Fork PRs are ignored by default (`STRATUS_PREVIEW_ALLOW_FORKS`).
- [x] Deploy matching non-preview environment branches on GitHub `push` (`STRATUS_GITHUB_DEPLOY_ON_PUSH`, default on) using the same approval/paused/lock checks as manual deploys.
- [x] Add Helm `secrets.githubWebhookSecret` / `secrets.githubToken`, PR preview comment updates (URL/status/commit/failure), preview dashboard HTTPS/log/commit/image/failure fields, and `pr-{n}.<base domain or preview suffix>` default hosts.
- [x] Automate GitHub webhook setup: Helm auto-generates and preserves `GITHUB_WEBHOOK_SECRET` when unset; connecting GitHub or setting/creating an application repository auto-registers the webhook (Pull requests + Pushes) via the org token; `stratus previews-setup <application>` / `POST /api/applications/{application}/previews/webhook` repairs or reports it; instructions in `docs/11`, `docs/12`, `docs/16`, CLI README.
- [x] Fix BuildKit cache reuse across build Jobs: mount Laravel Rust's Cargo `build-dir` (`/usr/local/cargo/build`) as a cache mount, cap buildkitd GC, and prune old layer snapshots after each cached build (`buildctl prune --keep-storage`), with configurable `build.cache.maxMb` (default 5000 MB) and a six-hourly safety prune. Verified live: cold preview build ~15m -> warm build ~2m with preview ready and PR comment updated; cache stayed bounded (~5.5G under the limit).

- [x] Roll out the new Applications page Deployments link and re-verify the full fresh-host acceptance on the upgraded Hetzner host; recorded in `docs/07` and `docs/23`.
- [x] Run the control-plane scheduler in the chart (`schedule:work` sidecar).

## 5. Blocked

| Item | Blocker |
|---|---|
| Public ACME / DNS-01 end-to-end | Needs a real domain + DNS provider credentials |
| Shared `ReverbCluster` + presence | Upstream `laravel-rust-reverb` has no Redis scaling |
| Real-cloud isolation + metadata denial | Needs a real cloud node |
| Terraform provider release/listing | Tag/release gate + registry submission |

---

## 6. Suggested order

1. ~~Owner approval → v0.2.0 tag/Release~~ Done loop 867 (tag `v0.2.0` on
   `9157f9d2`, Release workflow `51055278907`, bundle + GHCR digests +
   `make ghcr-rehearsal` verified). ~~Fresh-host PHP acceptance~~ Done loop 868.
2. ~~Fix fresh-host PHP findings~~ Done loop 869. ~~Cost model refinements and
   audit/usage export/retention tiers~~ Done loop 870. ~~v0.3.0 release and
   acceptance host upgrade~~ Done loop 871. ~~v0.4 Laravel Go plan~~ Done loop
   872 (`docs/39` + ADR-0013). ~~v0.4 Phase 0 (Laravel Go runtime
   abstraction)~~ Done loop 873. ~~v0.4 Phase 1 (Go base image)~~ Done loop
   874. ~~v0.4 Phase 2 (Go build plan + generated Dockerfile)~~ Done loop 875.
   ~~v0.4 Phase 3 (Go deploy lifecycle wiring)~~ Done loop 876. ~~v0.4 Phase 4
   (committed fixture + live build/deploy/rollback/wake)~~ Done loop 877.
   ~~v0.4 Phase 5 (queues and workers)~~ Done loop 878. ~~v0.4 Phase 6
   (scheduler and wake capture)~~ Done loop 879. Next: v0.4 Phase 7 (doctor
   rules + runtime summary). ~~v0.4 complete and released (loops 872-888);
   v0.5 external provider presets + Siren validation fixes + release (loops
   891-898).~~
3. **Owner domain + DNS credentials** → public DNS-01/custom-domain proof.
4. **Upstream Reverb presence** (or contribute Redis-backed presence) for
   horizontal WebSockets.
5. **Real cloud node with egress enforcement** → metadata denial proof.
6. **Optional follow-ups:** re-install the Hetzner acceptance host from the
   published v0.1.0/v0.2.0 digests; Terraform provider release/listing; npm
   tar 8.x and Debian fixes to drop the remaining 24 vulnerability exceptions;
   a dedicated MySQL operator.

---

## 7. Non-goals (do not count these as gaps)

No 300-app catalog, no general Docker/Compose panel, no CI system, no
billing/invoicing, no CDN/WAF network, no managed-Postgres reimplementation,
no customer-AWS provisioning in v1, no Windows/GPU/arbitrary manifests.
