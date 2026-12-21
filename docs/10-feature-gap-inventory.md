# Feature gap inventory — distance to feature complete

> Snapshot at **loop 855 (2026-12-21)**, status-verified against the tree and
> live kind validation. `docs/08-current-state.md` is the authoritative handoff
> and `docs/23-launch-checklist.md` is the release gate checklist.
>
> - **Done** — shipped, tested, verified (kind unless noted).
> - **Partial** — works, but a named contract or behavior is missing.
> - **Missing** — no code.
> - **Blocked** — needs something outside this repo (host, domain/DNS,
>   hardware, upstream crate, or owner approval).

## The headline

| Target | Meaning | Remaining surface | Blocker |
|---|---|---|---|
| **v0.1 / M1** | Siren deploys from GitHub to a real VPS | cold-install acceptance, public TLS/DNS, fresh-host remote MCP E2E, owner-tagged `v0.1.0` | host + domain/DNS + owner approval |
| **v0.3** | PHP/Laravel preview + agent fleet | no known code gaps; PHP runtime preview and fleet surface shipped and exercised on kind | fresh-host PHP validation rides v0.1 |
| **v1.0** | multi-target parity | multi-node Postgres HA validation, shared Reverb presence, real-cloud metadata denial test, real DNS-01 provider proof | hardware, upstream crate, real host, DNS creds |

**Structural gap:** Stratus still has never run on a real cloud host that
isn't this Mac. Every local acceptance loop (install, CNPG, Zot, BuildKit,
Siren, PHP fixtures, DR drill, agent fleet) is green on kind, and loop 854
rehearsed the one-command installer on a fresh Ubuntu 24.04 VM with published
GHCR digests and fixed six fresh-host bugs (CNPG server-side apply, BuildKit
AppArmor, console certificate issuer, gateway Service/Traefik edge routing,
gateway TLS, installer rollout waits). The first real-host install with public
DNS/ACME is the remaining v0.1 gate. Everything else in this file is either a bounded
follow-up or explicitly blocked.

---

## 1. v0.1 / M1 acceptance gaps

The acceptance clause is "Siren deploys from GitHub to `https://app.example.com`
on a 2 vCPU / 4 GB VPS in < 10 min".

| # | Gap | Status | Evidence / next action |
|---|---|---|---|
| 1 | **Real-host cold install** | **In progress — real host running** | Loop 855 installed on Hetzner CX23 (`49.12.105.22`) in 82s with published GHCR digests, 8/8 pods, and a public **Let's Encrypt** console certificate via ACME HTTP-01 on `console.apps.49-12-105-22.sslip.io`; login/dashboard/health/MCP 401 verified publicly. Remaining acceptance: connect private Siren GitHub repo, deploy Siren + managed resources/preview/backup-restore/agent approval/webhooks; optionally switch to owner domain. Record final run in `docs/07`. |
| 2 | **Public TLS + DNS** | **Blocked — domain/DNS** | Internal CA (`stratus-ca`) and chart-managed cert-manager issuer (ACME with DNS-01 rendering) are verified on kind; Let's Encrypt/public DNS-01 needs a real domain and provider credentials. Live probe: custom-domain HTTP→HTTPS, `forceHttps`, apex/`www.` SANs, cert rotation. |
| 3 | **First `v0.1.0` tag / GitHub Release** | **Blocked — owner approval** | Publishing, native amd64/arm64 builds, keyless signing, SBOM attestation, scanning, chart OCI prereleases, release dry-run and release verifier are shipped (loops 826-838, 849, 851). No tags or Releases exist; tag only after owner approves after cold-install acceptance. |
| 4 | **Fresh-host remote MCP E2E** | **Blocked — host (rides #1)** | Chart-managed `stratus/mcp` Deployment/Service at console ingress `/mcp` with `STRATUS_MCP_URL`/`STRATUS_TRUSTED_HOSTS` verified on kind (loop 848): initialize, tool catalog, bearer/scope/budget/client-pin, approval flow with human-only decide and single-use retry, usage attribution. Fresh-host half runs during cold-install acceptance. |
| 5 | **Real-cluster isolation + cloud metadata denial** | **Blocked — host (rides #1)** | gVisor/Kata classes, digest-pinned image policy, egress policy on Calico, and RuntimeClass plumbing for build/command/scheduler/app pods are verified on kind. Real cloud metadata endpoint denial must be tested on a real cloud node. |

**Resolved since the loop-530 snapshot:** images published to GHCR on native
amd64/arm64 runners with registry build cache and trixie base images (loops
826, 849, 851); dependency/image vulnerability gate with 24 documented
exceptions (loops 840, 851); legacy runtime and bookworm base GHCR tags retired
by guarded cleanup (loops 841, 850, 852); form-first UI redesigned and
owner-approved for v0.1 (loops 846-847); agent-first interface, remote MCP,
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
  (`rust:1.100-trixie`, `php:{8.5,8.6}-{fpm,octane}-trixie`), Node 26 default
  / Node 24 minimum, npm 12.2.3. Trixie removed the bookworm no-fix `zlib1g`,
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
Vault Transit unwrapping. No remaining gap.

### v0.3 — Scale and polish
Done: autoscaling, scale-to-zero, managed queues + failed jobs, metrics,
RBAC/tokens/audit, OpenAPI/MCP, email notifications, remote builders,
CycloneDX SBOM + secret scan, keyless cosign signing/attestations, PHP runtime
preview (FPM + Octane, PHP 8.5/8.6, Composer/npm build plans, fixtures).

### v1.0 — Multi-target
Done: multi-cluster targets (cluster-aware deploy/commands/secrets/routing,
second cluster, remote edge gateway, TLS sync, health, cross-cluster route
telemetry, ACME chart issuer rendering), bundled MySQL provisioning/metrics/
backups, bundled CNPG Postgres, SAML/OIDC, Terraform provider resources,
signing/scanning supply chain, UI and agent fleet.

Remaining: **real multi-node / HA validation and Postgres HA operator**,
**shared Reverb presence across nodes**, **real cloud metadata denial**,
**public ACME/DNS-01 provider proof**, and (release-gated) Terraform provider
release workflow/registry listing. External RDS/Neon/Aurora and ElastiCache
attach through the generic external database/cache resources; provider-specific
adapters and a dedicated MySQL operator are not built.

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
| First install + fresh-host acceptance | Needs a real host/cloud account and DNS (Oracle free tier needs Visa/MC; use prepaid/Amex-friendly VPS) |
| Public ACME / DNS-01 end-to-end | Needs a real domain + DNS provider credentials |
| First `v0.1.0` tag / GitHub Release | Owner approval after cold-install acceptance |
| Multi-node / HA validation | Needs a second node (~9 GB) and Postgres HA operator choice |
| Shared `ReverbCluster` + presence | Upstream `laravel-rust-reverb` has no Redis scaling |
| Real-cloud isolation + metadata denial | Needs a real cloud node |
| Terraform provider release/listing | Tag/release gate + registry submission |

---

## 6. Suggested order

1. **Real host + domain/DNS** — cold install, ACME, Siren deploy, backup/restore,
   fresh-host MCP + agent approval, record in `docs/07`.
2. **Owner approval → `v0.1.0` tag and Release** (tag workflow verifies and
   publishes the release bundle).
3. **Second node + Postgres HA operator** → multi-node/HA validation.
4. **Upstream Reverb presence** (or contribute Redis-backed presence) for
   horizontal WebSockets.
5. **Optional follow-ups:** Terraform provider release/listing; npm tar 8.x and
   Debian fixes to drop the remaining 24 vulnerability exceptions; additional
   external database/cache adapters.

---

## 7. Non-goals (do not count these as gaps)

No 300-app catalog, no general Docker/Compose panel, no CI system, no
billing/invoicing, no CDN/WAF network, no managed-Postgres reimplementation,
no customer-AWS provisioning in v1, no Windows/GPU/arbitrary manifests.
