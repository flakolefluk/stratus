# Feature gap inventory — distance to feature complete

> Snapshot at **loop 530**. Statuses below were checked against the tree
> (handlers, models, operator, chart), not taken from the plan on faith.
>
> - **Done** — shipped, tested, verified live on kind.
> - **Partial** — works, but a named contract or behavior is missing.
> - **Missing** — no code.
> - **Blocked** — needs something outside this repo.

## The headline

| Target | Meaning | Remaining surface | Loops (est.) |
|---|---|---|---|
| **v0.1 / M1** | Siren deploys from GitHub to a real VPS | install acceptance + publishing/ACME | **3–5** |
| **v0.3** | credible product for a small SaaS | 9 gaps | **15–22** |
| **v1.0** | parity + multi-target | 7 gaps | **25–40** |

**Stratus has never run on a host that isn't this Mac.** It can now build from
a git repository (loop 407), so install risk is the single structural gap. The
rest is narrower and mostly additive.

The honest read: v0.1 is close in feature count but carries install risk that
only a real host will surface. v1.0 is genuinely far — dominated by
multi-cluster targets, MySQL, and build isolation.

---

## 1. v0.1 / M1 acceptance gaps

The acceptance clause is "Siren deploys from GitHub to `https://app.example.com`
on a 2 vCPU / 4 GB VPS in < 10 min". Nothing here is glamorous; all of it is
between you and that sentence.

| # | Gap | Why it blocks acceptance | Evidence |
|---|---|---|---|
| 1 | **Never installed off kind** | Local-image install verified, including bundled Postgres through CNPG, the Zot registry, and BuildKit (loops 629/633/737/738: migrations, control plane, gateway, registry `/v2/_catalog`, BuildKit workers and a scratch build, healthy cluster); a fresh node still needs a real install. | `deploy/helm/stratus`, `scripts/install-local-release.sh`, `docs/08` |
| 2 | ~~**No published images**~~ | **Resolved (loop 826).** Repository is public (Apache-2.0); `Images` workflow publishes multi-arch `control-plane`/`operator`/`gateway`/`wake-proxy`/`mcp` plus Rust/PHP base images to `ghcr.io/flakolefluk/stratus/*` and chart defaults point there (ADR-0008). | `.github/workflows/images.yml` |
| 3 | ~~**No multi-arch build**~~ | **Workflow added (454).** buildx + QEMU builds control plane/operator/gateway/wake proxy for amd64+arm64 to OCI archives; CI-only verification. | `.github/workflows/images.yml` |
| 4 | ~~**Builds read a local directory, not a repo**~~ | **Done (loop 407).** `STRATUS_BUILD_IN_CLUSTER` set to `auto` or `true` clones the environment branch and builds the generated Dockerfile in a per-deployment Job (ConfigMap + ephemeral rootless BuildKit), records the digest, and cleans up. `commit_sha` records the resolved build commit (loop 410). | `services/build_job.rs`, `docs/07` |
| 5 | ~~**No GitHub connect**~~ | **Done (loops 421-423, 429).** Token and OAuth App connection, repository/branch pickers, framework detection, and private clone tokens. GitLab/Bitbucket providers remain. | `services/github.rs`, `docs/07` |
| 6 | **Public TLS + DNS untested** | Dev uses the local CA ClusterIssuer; the cert-manager bridge ships but has never talked to Let's Encrypt. No external-dns, so wildcard records are manual. | `certificates.rs`, `ingress.yaml` |
| 7 | ~~**No private registry credentials**~~ | **Done (loop 395).** `PUT/DELETE /api/environments/{env}/registry` writes a dockerconfigjson Secret and sets `spec.imagePullSecrets`; the operator applies it to every app workload and the control plane to command Jobs. Verified against an authenticated registry. | `environments.rs`, `secrets.rs`, `resources.rs` |
| 8 | ~~**Dev onboarding is a stub**~~ | **Done for the dev machine (loops 516/518):** `make dev` runs the local stack, `make doctor` checks it, `make preflight` checks a target cluster, and `docs/12` is the install runbook. Fresh-host acceptance still needs a host. | `scripts/dev.sh`, `docs/12` |

**Estimate:** 7–11 loops, with the install loop the least predictable.

---

## 2. Service parity (the 22-service map)

| # | Service | Status | What's actually missing |
|---|---|---|---|
| 1 | Identity & RBAC | **Partial** | OIDC SSO with PKCE, provisioning, and group-to-role mapping (loops 428/449); built-in owner/admin/manager/developer/member/finance/restricted/viewer roles (loops 481/482); SCIM 2.0 user provisioning, role groups, discovery, and replacement (loops 483/484/496/497), SAML 2.0 SP (Redirect/POST), IdP-initiated login, SP/IdP single logout, and replay protection (loops 485-490); named custom roles with explicit permission sets (loops 491/502); tokens can be scoped to one application (450), environment (453), or organization (494) |
| 2 | Source control | **Partial** | GitHub (token/OAuth, pickers, detection, CLI/MCP), GitLab, and Bitbucket connection with CLI/MCP (loops 421-436). All three providers support token and OAuth connection; no provider gaps remain. |
| 3 | App/env registry | **Done** | Staged config covers rollout settings and domain edits (with a badge on the app page) |
| 4 | Deploy orchestrator | **Done** | Commit-pinned hooks and API deploys (loop 411); releases snapshot config (encrypted, masked in API/UI), rollback restores it, and releases diff config |
| 5 | Build service | **Partial** | Git sources build in a Job from the generated Dockerfile (407), record the resolved commit (410), share a BuildKit cache PVC (426), and run on an existing sandbox RuntimeClass via `isolation.buildRuntimeClass` — validated under real gVisor BuildKit in loop 597. Build Jobs run without a service-account token and with CPU/memory/disk caps (598), egress policies (600/618), and opt-in admission-time image verification for tenant pods (758). Per-process limits are checked by `make preflight` and the k3s runbook installs with `pod-max-pids=512` (loop 760). Cosign signing and CycloneDX SBOM attestations for published images/charts ship (loops 827/829). |
| 6 | Runtime operator | **Done** | Multi-replica environments get an operator-managed PDB (loop 575); the `App`/`Build` CRD path is unused by the deploy flow. Multi-cluster remains separate. |
| 7 | Gateway | **Partial** | Per-environment blocked path prefixes (458), body limits (460), CIDR allowlists, rate limits, cache purges by host/tag/URL; WAF suites/edge integrations remain integrate-don't-build |
| 8 | Scheduler | **Done** | `schedule:list` runs from the dashboard/API (loop 401); scheduler CronJobs verified to run while the app sleeps; PHP deploys capture `schedule:list` UTC wake times and the operator wakes sleeping scale-to-zero environments when a task is due (loop 791); captured `schedule_wake_times`/`schedule_wake_count` and computed `schedule_next_wake_at` show on environment status API/OpenAPI/client, dashboard, and CLI `env-status` (loops 792/793) |
| 9 | Secrets | **Partial** | Masked + reveal-audited; staged values and organization-wide secrets live in K8s Secrets, the doctor promotes spec secrets, release snapshots are sealed at rest (408), sensitive `env` values are sealed in the `Environment` CR (414), staged settings are sealed in Postgres (417), and `maintenance:reseal-secrets` rotates/reseals all three (418). The key can come from a mounted file (`STRATUS_SECRET_KEY_FILE`) or a Vault Transit ciphertext (`vault:v1:` with `STRATUS_KMS_*`, loop 501); a failed unwrap aborts boot. |
| 10 | Domains/TLS | **Done** | Public ACME proof, external-dns, automated wildcard |
| 11 | Postgres | **Done** | HA validation, PITR drill on a real multi-node cluster; Prometheus exporter sidecar (loop 627) |
| 12 | MySQL | **Partial** | External MySQL via `external` + `url` (loop 398); bundled MySQL provisioning, stats, activity, terminate, user management, tuning, `mysqldump` backups/restore/verify/clone/schedules, and Prometheus metrics (loop 626) shipped, with a dedicated exporter user (loop 632). |
| 13 | Valkey | **Done** | — |
| 14 | Object storage | **Done** | External S3 (including R2) and bundled SeaweedFS via `objectStorage.enabled` |
| 15 | Managed queues | **Done** | SQS adapter, richer failed-job triage |
| 16 | WebSockets | **Partial** | Shared cluster + Redis presence (ADR-0006 defers it) |
| 17 | Observability | **Partial** | OTLP tracing (402), Sentry error tracking (405), retained logs (409-431), and a Prometheus `/metrics` endpoint with HTTP/status/duration/deployment/audit-checkpoint/Postgres-connection-saturation gauges, an opt-in ServiceMonitor, PrometheusRule alerts, a Grafana dashboard ConfigMap, and latest cache/queue gauges (loops 561-572, 762). Lifecycle rules remain with the prune tasks. |
| 18 | Metering | **Done** | Prometheus/OpenCost exports (post-1.0), storage/bandwidth rollups, `billing:read` gating on usage/cost endpoints (loop 507); per-environment compute replica-seconds + environment-scoped API requests with explicit unattributed boundary across API/CSV/CLI/MCP/dashboard (loop 772) |
| 19 | CLI / SDK / MCP | **Done** | CLI has `.stratus` defaults; generated TypeScript and Rust clients ship (339 methods, loops 430/442/466/503) with typed models for the 271 operations that return JSON and 232 models (loops 506-560); the other 68 endpoints are `204`/CSV/text/NDJSON/SQL/binary. MCP has 291 tools over stdio and remote Streamable HTTP with bearer auth, effect annotations, confirm/dry-run, profiles (`read`/`deploy`/`admin`), `/llms.txt` discovery, and fleet resources/prompts (loops 634-685). The control plane enforces the destructive gate for `actor=agent` tokens and serves dry-run plans (loop 638); scopes (`read/deploy/manage/admin`) and lifetime request budgets are enforced too (loop 639); deployment approvals are digest-bound with signed links and expiry (loop 640). |
| 20 | Previews | **Partial** | GitHub/GitLab/Bitbucket webhooks (451), in-place comments (400), `preview_database_branch` (419), and per-resource preview attachments for databases/caches/queues (loop 493). |
| 21 | Backup/restore | **Done** | Restore-to-new-cluster, PITR verification; Job pods are cleaned with their backups (loop 631); second-cluster DR drill with a real registry rehearsed (`make dr-rehearsal`, loop 774) |
| 22 | Audit/compliance | **Done** | SSO, client IP/user-agent on audit rows (456), `audit:read` gating on listings/exports and admin-only pruning (505), admin gating on global maintenance triggers (508), SOC2-style controls (v1.0) |

---

## 3. Cross-cutting gaps (in no release bullet, still needed)

| Gap | Why it matters now |
|---|---|
| ~~**Registry retention / GC**~~ | **Done (loop 396).** Environment images and the last 10 deployments per environment survive; everything else is deleted through the OCI API, with a daily task, CLI, API, and MCP surface. |
| ~~**Secrets at rest**~~ | **Done (loops 408/414/417/418).** Release snapshots, sensitive CR env values, and staged Postgres settings are AES-256-GCM sealed; `maintenance:reseal-secrets` rotates all three. Vault Transit unwrapping is built in (loop 501); sealed box storage remains a deployment choice. |
| **Build isolation enforcement** | **Partial (loops 590-598, 618, 758, 760).** RuntimeClass plumbing covers build, command, scheduler, and tenant app pods; the chart takes existing gVisor/Kata classes. gVisor `runsc` is installed in the dev node and validated for tenant pods/commands and the in-cluster BuildKit build Job (image built and pushed under `4.19.0-gvisor`). Build and command pods run with no service-account token and explicit CPU/memory/ephemeral-storage caps (loop 598). Metadata-blocking egress policies ship opt-in (loop 600) and denial was proven on Calico (loop 618). Admission-time image verification (`isolation.imagePolicy`: allowed registry prefixes and/or digest pinning for all tenant pods via `ValidatingAdmissionPolicy`) ships opt-in (loop 758). Per-process (pids) limits are a kubelet setting: the k3s runbook installs with `--kubelet-arg pod-max-pids=512` and `make preflight` warns when a node's `podPidsLimit` is unlimited (loop 760). Remaining: real-cluster runtime install and a real cloud metadata endpoint. |
| ~~**Log retention**~~ | **Done (loops 409/412/413/415/420/431).** Hourly chunks, pruned daily, dashboard/search/export, an S3 sink, and sink retention. |
| ~~**Error tracking**~~ | **Done (loops 402/405).** OTLP tracing and Sentry error tracking are wired. |
| ~~**Generated SDKs**~~ | **Done (loop 430).** TypeScript schema types plus a generated Rust client (337 methods) checked in CI, with typed models for schema-backed operations (232 models / 271 methods, loops 506-560). |
| **Terraform provider** | **Partial (loops 601-604).** `packages/terraform-provider` is a Go provider (ADR-0009) covering `stratus_organization` (loop 746) and organization secrets (loop 749), `stratus_application` (approval/notification webhooks, log drain, root directory, preview branching, BuildKit address, alert thresholds; loops 739/741), `stratus_environment`, `stratus_environment_variable`/`stratus_environment_secret` (loop 744), `stratus_domain` (loop 740), `stratus_preview` (loop 743), `stratus_cluster` (loop 745), `stratus_token` (loop 742), `stratus_database`, `stratus_cache`, `stratus_queue`, and `stratus_bucket`, with import for all except tokens/secrets (write-only), plus `stratus_organization`/`stratus_application`/`stratus_environment` data sources (loop 605; organization expanded in loop 750), cluster/domain/preview data sources (loop 747), database/cache/queue/bucket data sources (loop 748), a token data source (loop 750), environment/organization secret-key data sources (loop 751), deployment/doctor data sources (loop 753), and `stratus_reverb` managed WebSockets (loop 752), and plan/apply/destroy verified against the live API. Release artifacts and a tag workflow ship (loop 606); publishing still needs Actions billing and a registry listing. |
| **Chart production hardening** | **Done (loops 564-565).** PDBs for multi-replica components, opt-in NetworkPolicy, control-plane HPA, topology spread, and seccomp `RuntimeDefault` are in the chart and pass `helm lint` plus a server dry-run. |
| **Helm OCI publish + upgrade path** | Install and upgrade were exercised end-to-end on the cluster (loop 500): migrations in an init container, `SERVER_HOST=0.0.0.0`, release-scoped names (499), config/secret checksums that roll pods, and `operator.enabled`. Local OCI packaging, push, read-back, template, and cosign signing/verification with a local key were verified (loops 510/514). First-party images can be pinned by digest (`image.digest`, `operator.image.digest`, `gateway.image.digest`, `operator.wakeProxyImage.digest`) and the upgrade/rollback path is documented in `docs/12` and the chart README (loop 769, verified with a digest-pinned release on kind). Chart and provider packaging attach the CycloneDX SBOM, secret-scan report, release manifest, checksums, and bundle (loop 770; verified against a local OCI registry). A throwaway v0.1 → v0.2 chart/upgrade rehearsal (`make upgrade-rehearsal`, loop 771) verified the migrate init container, data/sealing-key survival, backup/restore, CRD apply, and the forward-only rollback rule. Public publishing and CI keyless signing still need credentials/identity. |
| **Versioned docs site** | **Done (loop 773).** `scripts/docs-site.py` / `make docs-site` renders every doc plus `CHANGELOG.md` into versioned HTML with a `versions.json` index and a deterministic `stratus-docs-<version>.tar.gz`; `make docs-check` verifies links/anchors/determinism, and chart/release packaging attaches the archive. Public hosting is part of the fresh-host acceptance. |
| ~~**Community files**~~ | **Done (loop 406).** Contributing workflow, private security reporting with the threat model, and the Contributor Covenant. |

---

## 4. Release-scoped remainder

### v0.2 — Real environment
Done: worker/queue resources, scale-to-zero, scheduler resource + runs, Postgres
+ Valkey managed, env precedence/`${REF}`, health checks + rollback, deploy
hooks + webhooks, previews.

Remaining: none for key delivery — mounted key files (loop 480) and Vault Transit unwrapping (loop 501) are done.

### v0.3 — Scale and polish
Done: autoscaling (HPA), scale-to-zero, managed queues + failed jobs, metrics
dashboard, RBAC + tokens + audit, OpenAPI + MCP, email notifications.

Remote builders are per-application (448) and CycloneDX SBOMs ship (504) with a secret scan attached to release packaging (770); cosign signing and SBOM attestations ship (loops 827/829) (cache quota/GC shipped in 433).

### v1.0 — Multi-target
Remaining: **multi-cluster targets** (registry 609, deploy routing 610, managed
resources 612, Reverb/previews/org secrets 613, edge routing 614, real second
cluster 615, edge gateway 616, remote-edge TLS sync 617, edge health 619,
cross-cluster route telemetry 620, ACME via a chart-managed cert-manager
issuer 621 (DNS-01 renders; real-provider credentials unverified), bundled
MySQL provisioning 622, stats/activity/users 623, tuning 624, backups 625, metrics 626, Postgres metrics 627, MySQL version selection 628, local install smoke test 629, bundled CNPG install 633), **HA Postgres/PITR on multiple nodes**,
**remaining external adapters** (~~SQS~~ done in 607; ~~ECR~~ done in 599 — RDS/Neon/Aurora and ElastiCache attach via external database/cache), **bundled MySQL
operator**, ~~**SAML**~~ (OIDC 428, SAML 485), **Terraform provider** (application/environment resources shipped in 601), **security hardening** (gVisor/Kata validated in the dev node including BuildKit, loops 595-597; digest-pinned image policy in 608; egress policies proven enforced on Calico in 618; cosign signing and SBOM attestations shipped in 827/829; real-cloud metadata denial pending).

---

## 5. Blocked

| Item | Blocker |
|---|---|
| Multi-node / HA validation | Needs a second node (~9 GB) and a host that isn't this Mac |
| Shared `ReverbCluster` + presence | Upstream `laravel-rust-reverb` has no Redis scaling |
| Public ACME end-to-end | Needs a real domain + public host |
| First install | Needs a free-tier or paid host (Oracle A1 recommended) |

---

## 6. Suggested order (next ~15 loops)

Dependency-first, cheapest unblockers first:

1. ~~Private registry pull credentials~~ (done, 395).
2. ~~Registry retention / GC~~ (done, 396).
3. ~~Staged config diff~~ (done).
4. ~~Git-source build~~ (407/410/426).
5. ~~GitHub connect~~ (421-423/429).
6. ~~Deploy-hook rate limiting~~ (done).
7. **Publish workflow + multi-arch images** — needed before any install.
8. **First install on a real host** — the actual M1 gate.
9. ~~Log retention/search/drains/sink~~ (409-431).
10. ~~Error tracking/tracing~~ (402/405).
11. ~~External MySQL/object storage~~ (398/399).
12. ~~OIDC SSO~~ (428), ~~importers~~ (424/425/427).
13. ~~**SAML**~~ (485), **remote builders**, ~~**CycloneDX SBOM**~~ (504), **cosign signing**.
14. ~~**Terraform provider**~~ (601-606: six resources, three data sources, import for all, release script + tag workflow, verified with live acceptance tests; GitHub Action shipped in 440). Remaining: run the release workflow and list it on the registry once Actions billing is restored.

---

## 7. Non-goals (do not count these as gaps)

No 300-app catalog, no general Docker/Compose panel, no CI system, no
billing/invoicing, no CDN/WAF network, no managed-Postgres reimplementation,
no customer-AWS provisioning in v1, no Windows/GPU/arbitrary manifests.
