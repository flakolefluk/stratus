# Launch checklist

> For a v0.1/v1.0 launch. Items marked **blocked** need an external decision,
> credentials, or hardware; everything else is verifiable on kind today.

## 1. Images and supply chain

- [x] Local-image second-release install smoke test (`make install-local`).
- [x] Publish multi-arch images to GHCR: the public repository
  (`github.com/flakolefluk/stratus`) runs the `Images` workflow on `main`,
  pushing `control-plane`/`operator`/`gateway`/`wake-proxy`/`mcp` (moving dev tag
  `main` + immutable full-commit `sha-<40 hex>` tags; version tags are
  reserved for future tagged releases) and base images
  `rust:1.100-trixie` + `php:{8.5,8.6}-{fpm,octane}-trixie` to
  `ghcr.io/flakolefluk/stratus/*` with SBOM/secret-scan artifacts and keyless
  attestations; the chart publishes unique `<chart>-dev.g<sha>` prereleases
  (loop 826/827/829, ADR-0008). Publishing and release procedures are
  documented in `docs/38-releasing-and-publishing.md`; `v0.1.0`, `v0.2.0`, `v0.3.0`, `v0.4.0`, and `v0.5.0` are released.
  Manual dispatch of `images.yml` supports `images=<targets>` and
  `force_all=true` so recovery rebuilds only what is needed (loop 842).
  Optional base-image digest pinning reads `release.base_images` from a
  release manifest via `STRATUS_BASE_IMAGE_MANIFEST` (runtime specs declare
  their manifest keys; malformed manifests fail closed and explicit registry
  overrides still win; loop 843).
- [x] Native multi-arch builds and build cache: `Images`/`Release` build
  `linux/amd64` on `ubuntu-24.04` and `linux/arm64` on free public-repo
  `ubuntu-24.04-arm` (no QEMU), push per-arch digests, merge with
  `docker buildx imagetools create`, sign/attest/scan the merged manifest,
  and use scoped GHCR registry cache tags (`buildcache-*`, protected by GHCR
  cleanup; loop 849, 2026-12-20).
- [x] Debian trixie base images and exception pruning: all base, service, and
  local Dockerfiles plus published tags moved from bookworm to trixie
  (`rust:1.100-trixie`, `php:{8.5,8.6}-{fpm,octane}-trixie`); trixie removes
  the `zlib1g`, `zlib1g-dev`, `libsqlite3-0`, and `libaom3` no-fix exceptions,
  leaving 24 (22 npm-bundled tar advisories + trixie-unfixed `libxml2` and
  `linux-libc-dev`), all expiring 2027-03-18 (loop 851, 2026-12-20).
- [x] **decision made (ADR-0012) — hardening and live private-registry proof
  done** Put Zot/BuildKit in the install path: bundled Zot + rootless
  BuildKit is the default for single-host/quickstart installs
  (single-cluster/non-HA), while external registry/BuildKit is a first-class
  configurable mode (`registry.enabled=false` + `registry.url`,
  `buildkit.enabled=false` + `buildkit.addr`). Loop 844 wired chart
  credentials/CA/insecure/API URL, control-plane build Job push credentials
  (`DOCKER_CONFIG` config.json Secret), automatic `stratus-registry-pull`
  pull secret attachment to environment CR/pods/command Jobs, buildkitd
  HTTP/CA for push + base-image hosts, k3s installer
  `STRATUS_REGISTRY_MODE=external`/`STRATUS_BUILDKIT_*` flags, and
  chart/installer tests. Loop 845 completed the live authenticated proof:
  fixed the pull-secret `string_data` encoding and the CR `[]string`
  `imagePullSecrets` shape, then built/pushed/pulled a PHP fixture through an
  authenticated Zot and served `/up` + `/fixture` via the gateway.
- [x] Keyless cosign signing and verification: the `Images` workflow signs
  every pushed image (runtime + base) and the published OCI chart keyless with
  GitHub Actions OIDC (Fulcio/Rekor), verifies each signature against the exact
  workflow identity, and `scripts/cosign-release.sh` verifies published
  artifacts for operators (loop 827; local key signing stays supported).
- [x] Publish the Helm chart to GHCR (`ghcr.io/flakolefluk/stratus/charts`)
  from the `Images` workflow with SBOM, secret scan, docs, manifest, checksums,
  and release bundle artifacts (loop 827).
- [x] Tag-triggered release workflow (`.github/workflows/release.yml`):
  validates `vX.Y.Z` against `Chart.yaml`, publishes immutable `X.Y.Z` +
  `sha-<full SHA>` images and the `X.Y.Z` chart signed/attested keyless under
  the tag identity, verifies base-image digests, and assembles the
  digest-pinned release manifest/bundle and GitHub Release (loop 833;
  offline-tested, first real tag release still to run).
- [x] All GitHub Actions pinned to full commit SHAs with version comments
  (`scripts/check-action-pins.py` enforced in `make ci` and CI; loop 839).
- [x] Dependency and image vulnerability scanning gate: Trivy scans
  repository dependencies in CI and every pushed runtime/base image digest in
  Images and Release; `scripts/vuln-gate.py` enforces
  `scripts/vulnerability-policy.json` (CRITICAL blocks even unfixed, HIGH
  blocks with a fix, exceptions require justification and <=90-day expiry,
  malformed reports fail closed; offline tests + workflow assertions; loop
  840).
- [x] Legacy GHCR tag cleanup tooling and execution:
  `scripts/ghcr-legacy-cleanup.py` plan-first runtime cleanup (`plan`/`apply
  --confirm-delete-legacy`) and bookworm base cleanup (`plan-base`/`apply-base
  --confirm-retire-bookworm-base-tags`), with a target-selector guarded
  `workflow_dispatch` job in `ghcr-cleanup.yml` (offline tests in
  `scripts/test-ghcr-cleanup.py`). Runtime legacy tags were retired in loops
  841/850 (remaining `0.1.0`/`sha-9fa66d7` versions deleted) and superseded
  bookworm base/buildcache tags in loop 852 (7 versions deleted; 206 kept).
  GHCR now holds only current trixie base tags, shared buildcache tags, and
  signatures/attestations.
- [x] Local release dry run (`make release-dry-run`): works the complete
  release manifest/bundle path against a throwaway local Zot repository with
  local-key cosign and stubbed image manifests, then cleans up (loop 834;
  live-verified on local Zot).
- [x] SBOM generation and secret scan in CI are present (`make ci`); attach
  them to the release. `scripts/secret-scan.py` writes a redacted JSON report
  and fails closed; `scripts/release-artifacts.py` wires the SBOM, scan,
  manifest, checksums, and release bundle into `make chart-publish` and the
  provider release workflow (loop 770; verified against a local OCI registry).
- [x] Pin first-party image digests in the chart (`image.digest`,
  `gateway.image.digest`, `operator.image.digest`,
  `operator.wakeProxyImage.digest`) and document the upgrade path in `docs/12`
  and the chart README (loop 769; rendered/validated on kind).
- [x] Opt-in admission-time image policy for tenant pods (allowed registry
  prefixes and/or digest pinning; loop 758).

## 2. Install and upgrade

- [x] One-command k3s installer and Helm chart render/lint.
- [x] CNPG Postgres install verified; bundled MySQL story verified.
- [x] `make hosts`, local CA, ACME chart issuer, TLS sync to remote edges.
- [x] **Cold install verified on a real host** — Hetzner CX23
  (`49.12.105.22`), installed Stratus in 82s with Let's Encrypt console TLS via
  ACME HTTP-01 on temporary `sslip.io` DNS; loop 856 fixed the fresh-host
  findings (chart auth default, control-plane/operator RBAC, scheduler sidecar,
  gateway namespace, auto certs, env/APP_KEY, preview APP_URL, registry
  NodePort, deploy-command resources, live build logs) and re-verified the full
  Siren acceptance scenario on chart revision 4. Optional: switch from
  `sslip.io`/placeholder ACME email to the owner's domain.
- [x] Upgrade from v0.1 to v0.2 with migrations and rollback notes
  (`scripts/rehearse-upgrade.sh` / `make upgrade-rehearsal`, loop 771;
  re-run against the published `v0.1.0` chart and digest-pinned images on kind
  in loop 862 and on a temporary real Hetzner host in loop 865 with
  `scripts/rehearse-upgrade-host.sh`; recorded in `docs/07` and tightened in
  `docs/28`).
- [x] Backup/restore of the control-plane Postgres itself (script + restore drill, loop 761).

## 3. Identity and access

- [x] Dashboard password, OIDC, SAML wiring, session revocation.
- [x] Users, memberships, org/application/environment roles and permissions.
- [x] Scoped API tokens: actor, capability, bindings, budgets, client/IP pins,
  expiry, rotation overlap, updates.
- [x] Agents cannot decide approvals; signed no-login links for humans.
- [x] Document the break-glass admin procedure and key rotation
  (`docs/36-operations-runbook.md` sections 6-7; rehearsed live in loop 767).
- [x] Audit every credential creation/rotation/deletion (loop 768: expiry
  rejection, rotation pruning, canonical database-user actions, user-delete
  token revocation, deploy-hook token redaction, audit-subscription secret
  flags, delete cascades, and `secrets.resealed`; verified live on kind).

## 4. Delivery and data

- [x] Zero-downtime deploys, rollback, retry, cancel, restart, canary.
- [x] Staged config, sealed snapshots, doctor rules, previews.
- [x] Managed Postgres/MySQL/Valkey/queues/buckets/backups/Reverb.
- [x] Read replicas, PITR, restores, verify, clone, schedules, metrics sidecars.
- [x] Fresh-host PHP/Laravel acceptance on published v0.2.0 (loop 868):
  temporary Hetzner cpx32 with public Let's Encrypt TLS, managed Postgres/
  Valkey + Horizon, scheduler, FPM + Octane zero-downtime deploys, rollback,
  scale-to-zero wake (11.82s), previews + DB branch refresh/delete, Reverb env
  injection, logs/usage. Findings fixed in loop 869: build-time `.env`
  quoting for values with spaces, failed-jobs exec container/`pods/exec` RBAC
  on Kubernetes 1.37, `helm --wait` on the WaitForFirstConsumer build-cache
  PVC, and stale `docs/30` statuses.
- [x] Multi-node HA: validated on a 3-node k3s embedded-etcd cluster with
  bundled CNPG `postgres.instances=3`, control-plane/gateway/operator/mcp
  replicas=2, PDBs/topology spread, operator leader election, and Postgres/
  operator/node failure drills (loop 866). Bundled Valkey stays single-replica
  and Reverb presence stays pinned to one pod; scale `cnpg-controller-manager`
  to 2 replicas for Postgres operator HA.
- [ ] **blocked — DNS creds** DNS-01 against a real provider.
- [x] Disaster recovery drill on a second cluster with a real registry
  (`scripts/rehearse-disaster-recovery.sh` / `make dr-rehearsal`, loop 774:
  backup primary DB, pull first-party/probe images from Zot, restore into a
  second kind cluster, verify sealed snapshots and restore of keys, deploy a
  probe app from Zot, and serve it through the DR gateway; cleaned up).

## 5. Agent fleet

- [x] Remote MCP + profiles + client setup; `/llms.txt` (dev stack).
- [x] **Fresh-install remote MCP verified** — chart-managed MCP deployed,
  console ingress `/mcp` route and `STRATUS_MCP_URL`/`/llms.txt` live; verified
  on the fresh Hetzner host: `401` without/invalid token, admin/`read`/
  `deploy` profiles (291/87/98 tools), agent token scopes/budgets/client pins/
  `require_approval`, destructive `428`/dry-run/confirm, `202` approval →
  human approve → single-use `X-Stratus-Approval` retry (`409` reuse), agent
  cannot decide approvals or mint human tokens, signed no-login approval page,
  usage attribution, and signed approval webhooks. (`docs/13` limits refreshed
  in loop 856.)
- [x] Effect gate, dry-run, action approvals, deployment approvals.
- [x] Usage attribution/series/spikes/cost/CSV and dashboard/CLI/MCP surfaces.
- [x] Retrying signed webhooks (approvals, budgets, spikes, expiry, audit),
  per-org secret, delivery inspection.
- [x] Audit client column/filter and audit subscription client filters.
- [x] Fleet overview command, token inventory with usage, review prompts.
- [x] Retention for usage, deliveries, audit.
- [x] Per-application webhook URLs for approvals (loop 736).
- [x] Environment-level compute attribution: `GET /api/usage/environments`
  (+ CSV, CLI `usage-environments`, MCP `get_environment_usage` /
  `stratus://usage/environments`, dashboard table) shows hourly compute
  replica-seconds per environment next to environment-scoped API requests and
  exposes the rest as `unattributed_api_requests` (loop 772).
- [x] Load test with a simulated fleet (many tokens, concurrent requests,
  budget exhaustion, approval storms): `scripts/fleet-rehearsal.py` +
  `make load-fleet` (loop 763; baseline and capacity notes in docs/14).

## 6. Operations

- [x] Health endpoints, `/healthz` on MCP, doctor, audit integrity checkpoints.
- [x] Retention jobs, backup alerts, certificate/domain/queue/route/health alerts.
- [x] Metrics endpoint, route traffic aggregation, gateway metrics.
- [x] Alerting on control-plane/gateway availability and DB connection
  saturation (`StratusControlPlaneDown`, `StratusGatewayDown`,
  `StratusPostgresConnectionSaturation`).
- [x] Runbook rehearsals: Postgres down, operator down, gateway down, webhook
  endpoint down, disk full (`docs/36-operations-runbook.md`, loop 765).
- [x] Capacity plan for N apps/environments/previews per cluster
  (`docs/35-capacity-plan.md`, `scripts/capacity-plan.py`, loop 764).

## 7. Documentation

- [x] Plan, teardown, service map, dogfood contract.
- [x] Current-state handoff, per-loop verification record, session notes.
- [x] Agent quickstart, fleet runbook, interface/environment references,
  architecture/threat model, testing guide, release notes, cookbook, glossary.
- [x] Versioned docs site and per-release changelog (`scripts/docs-site.py`,
  `make docs-site`): builds `<version>/` pages from every `docs/**/*.md` plus
  `CHANGELOG.md`, a root `versions.json`/index, and a deterministic
  `stratus-docs-<version>.tar.gz`; attached to chart/release packaging
  (`scripts/chart-publish.sh`, `scripts/release-artifacts.py`) and checked by
  `make docs-check` (links, anchors, determinism; loop 773). Serving it from a
  public host remains part of section 8 final acceptance.

## 8. Final acceptance

- [x] **UI redesign + owner approval (owner-approved for v0.1, 2026-12-18)** —
  dark operator theme synthesized from local `extract-taste`
  canvases (GitHub, Linear, Spotify, Netflix, Shopify; local-only/not
  committed), shared sidebar/topbar shell, form-first primitives, and all
  Inertia pages migrated (pass 1 loop 846: auth pages, Dashboard,
  Applications, Approvals, API tokens, Users, Error, AuditTimeline; pass 2
  loop 847: all 31 remaining pages + ResourceGrants). Every action is a pill
  button with consistent row/form alignment; dense settings/create forms have
  labels/hints/help/error states, switches, grouped panels, tables, empty
  states, responsive sidebar drawer, accessible focus rings. **Owner approved
  the UI for v0.1 on 2026-12-18;** host/domain acceptance and fresh-install
  remote MCP verification are complete (loops 856-859); the remaining
  `v0.1.0` gate is owner approval to freeze/tag/publish.
- [x] Fresh host, fresh cluster, published images, domain + TLS, Siren deploy,
  database, cache, queue, Reverb, preview, backup/restore, agent deploy with an
  approval, usage + webhook verification (loop 856; `docs/07`).
- [x] `make ci` and `make doctor` green on the release commit (loop 775:
  `make ci` now includes the Terraform provider Go checks, `make docs-check`
  passed, and the run is recorded in `docs/07`).
- [x] Record the acceptance run in `docs/07` (loop 856).
- [x] Freeze/tag `v0.1.0` and publish the GitHub Release — owner approved 2026-12-22; tag `v0.1.0` on `82a0acf`, Release workflow `50945452319` success, release bundle verified, GHCR rehearsal passed.
- [x] Freeze/tag `v0.2.0` and publish the GitHub Release — owner approved 2026-12-22; tag `v0.2.0` on `9157f9d2`, Release workflow `51055278907` success, release bundle verified offline, GHCR `0.2.0` digests match the manifest, `make ghcr-rehearsal` passed (loop 867).
- [x] Freeze/tag `v0.3.0` and publish the GitHub Release — owner approved 2026-12-22; tag `v0.3.0` on `43803db8`, Release workflow `51100214893` success, GitHub Release with 7 assets, release bundle verified offline, GHCR `0.3.0` digests match the manifest, acceptance host upgraded from v0.2.0 with data preserved (loop 871).
- [x] Freeze/tag `v0.4.0` and publish the GitHub Release — owner approved 2026-12-22; tag `v0.4.0` on `d1753a01`, Release workflow `51160932887` success, GitHub Release with 7 assets, release bundle verified offline (SBOM 845 components, secret scan clean 854 files), GHCR `0.4.0` digests match the manifest, keyless signatures verified, acceptance host upgraded from v0.3.0 to revision 18 with data preserved (loop 888).
- [x] Freeze/tag `v0.5.0` and publish the GitHub Release — owner approved 2026-12-23; tag `v0.5.0` on `6204cbca`, Release workflow `51389866324` success, GitHub Release with 7 assets, release bundle verified offline (SBOM 845 components, secret scan clean 856 files), GHCR `0.5.0` digests match the manifest, keyless release signatures + SBOM attestation verified, acceptance host upgraded from v0.4.0 to revision 19 with data preserved (loop 898).

## Known non-blockers

- Shared Reverb presence across replicas (pinned today).
- Multi-cluster apps choose one cluster's edge (no global anycast).
- Cost model prices compute, storage, and requests; invoices/payment integration remain optional and out of scope.
