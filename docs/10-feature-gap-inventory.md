# Feature gap inventory — distance to feature complete

> Snapshot at **loop 431**. Statuses below were checked against the tree
> (handlers, models, operator, chart), not taken from the plan on faith.
>
> - **Done** — shipped, tested, verified live on kind.
> - **Partial** — works, but a named contract or behavior is missing.
> - **Missing** — no code.
> - **Blocked** — needs something outside this repo.

## The headline

| Target | Meaning | Remaining surface | Loops (est.) |
|---|---|---|---|
| **v0.1 / M1** | Siren deploys from GitHub to a real VPS | 6 gaps, 1 structural | **6–10** |
| **v0.3** | credible product for a small SaaS | 14 gaps | **25–35** |
| **v1.0** | parity + multi-target | 10 gaps | **40–60** |

**Stratus has never run on a host that isn't this Mac.** It can now build from
a git repository (loop 407), so install risk is the single structural gap. The
rest is narrower and mostly additive.

The honest read: v0.1 is close in feature count but carries install risk that
only a real host will surface. v1.0 is genuinely far — dominated by
multi-cluster targets, MySQL, importers, SSO, and build isolation.

---

## 1. v0.1 / M1 acceptance gaps

The acceptance clause is "Siren deploys from GitHub to `https://app.example.com`
on a 2 vCPU / 4 GB VPS in < 10 min". Nothing here is glamorous; all of it is
between you and that sentence.

| # | Gap | Why it blocks acceptance | Evidence |
|---|---|---|---|
| 1 | **Never installed off kind** | The chart, secrets, storage classes, CNPG, Zot-on-PVC, and cert-manager have only ever run in the dev cluster. | `deploy/helm/stratus`, `docs/08` |
| 2 | **No published images** | Values point at `ghcr.io/stratus/control-plane:0.1.0`; nothing publishes it. The repo is private, so pulls need credentials too. | `deploy/helm/stratus/values.yaml` |
| 3 | **No multi-arch build** | Mac/kind and any ARM host are arm64; GitHub runners are amd64. Needs buildx or `ubuntu-24.04-arm`. | `.github/workflows/ci.yml` |
| 4 | ~~**Builds read a local directory, not a repo**~~ | **Done (loop 407).** `STRATUS_BUILD_IN_CLUSTER` set to `auto` or `true` clones the environment branch and builds the generated Dockerfile in a per-deployment Job (ConfigMap + ephemeral rootless BuildKit), records the digest, and cleans up. `commit_sha` records the resolved build commit (loop 410). | `services/build_job.rs`, `docs/07` |
| 5 | **No GitHub connect** | No OAuth app, repo listing, branch picker, or framework detection. The only GitHub surface is the previews webhook. | `routes/api.rs:393` |
| 6 | **Public TLS + DNS untested** | Dev uses the local CA ClusterIssuer; the cert-manager bridge ships but has never talked to Let's Encrypt. No external-dns, so wildcard records are manual. | `certificates.rs`, `ingress.yaml` |
| 7 | ~~**No private registry credentials**~~ | **Done (loop 395).** `PUT/DELETE /api/environments/{env}/registry` writes a dockerconfigjson Secret and sets `spec.imagePullSecrets`; the operator applies it to every app workload and the control plane to command Jobs. Verified against an authenticated registry. | `environments.rs`, `secrets.rs`, `resources.rs` |
| 8 | **Dev onboarding is a stub** | `make dev` prints instructions instead of bootstrapping; the installer assumes a preinstalled k3s. | `Makefile:43` |

**Estimate:** 7–11 loops, with the install loop the least predictable.

---

## 2. Service parity (the 22-service map)

| # | Service | Status | What's actually missing |
|---|---|---|---|
| 1 | Identity & RBAC | **Partial** | OIDC SSO with PKCE and provisioning (loop 428); SAML, custom roles, and full app/env scoping remain |
| 2 | Source control | **Partial** | GitHub token connection, OAuth App install, repository/branch pickers, private clone tokens, CLI/MCP commands, and framework detection (loops 421-423/429). Remaining: GitLab, Bitbucket |
| 3 | App/env registry | **Done** | Staged config covers rollout settings and domain edits (with a badge on the app page) |
| 4 | Deploy orchestrator | **Done** | Commit-pinned hooks and API deploys (loop 411); releases snapshot config (encrypted, masked in API/UI), rollback restores it, and releases diff config |
| 5 | Build service | **Partial** | Git sources build in a Job from the generated Dockerfile (407), record the resolved commit (410), and share a BuildKit cache PVC across Jobs (426); remaining: cache quota/GC, remote builders, SBOM/cosign |
| 6 | Runtime operator | **Done** | Multi-cluster; `App`/`Build` CRD path is unused by the deploy flow |
| 7 | Gateway | **Partial** | WAF/edge rules, edge integrations (explicitly integrate-don't-build); response cache purges by host, tag, or URL |
| 8 | Scheduler | **Done** | `schedule:list` runs from the dashboard/API (loop 401); scheduler CronJobs verified to run while the app sleeps |
| 9 | Secrets | **Partial** | Masked + reveal-audited; staged values and organization-wide secrets live in K8s Secrets, the doctor promotes spec secrets, release snapshots are sealed at rest (408), sensitive `env` values are sealed in the `Environment` CR (414), staged settings are sealed in Postgres (417), and `maintenance:reseal-secrets` rotates/reseals all three (418). Remaining: sealed box/KMS |
| 10 | Domains/TLS | **Done** | Public ACME proof, external-dns, automated wildcard |
| 11 | Postgres | **Done** | HA validation, PITR drill on a real multi-node cluster |
| 12 | MySQL | **Partial** | External MySQL via `external` + `url` (loop 398); bundled operator later |
| 13 | Valkey | **Done** | — |
| 14 | Object storage | **Done** | External S3 (including R2) and bundled SeaweedFS via `objectStorage.enabled` |
| 15 | Managed queues | **Done** | SQS adapter, richer failed-job triage |
| 16 | WebSockets | **Partial** | Shared cluster + Redis presence (ADR-0006 defers it) |
| 17 | Observability | **Partial** | OTLP tracing (402), Sentry error tracking (405), an hourly log archive with daily pruning (409), a dashboard archive panel (412), archive search (413), NDJSON export (415), an S3 sink (420), and sink retention (431); lifecycle rules handled by the prune task |
| 18 | Metering | **Done** | Prometheus/OpenCost exports (post-1.0), storage/bandwidth rollups |
| 19 | CLI / SDK / MCP | **Partial** | CLI has `.stratus` defaults; generated TypeScript and Rust clients ship (Rust 302 methods, loop 430). Remaining: typed Rust response models |
| 20 | Previews | **Partial** | PR comments post once and edit in place on every push (loop 400); `preview_database_branch` branches the database per application (loop 419). Remaining: per-resource policies for caches/queues |
| 21 | Backup/restore | **Done** | Restore-to-new-cluster, PITR verification |
| 22 | Audit/compliance | **Done** | SSO, SOC2-style controls (v1.0) |

---

## 3. Cross-cutting gaps (in no release bullet, still needed)

| Gap | Why it matters now |
|---|---|
| ~~**Registry retention / GC**~~ | **Done (loop 396).** Environment images and the last 10 deployments per environment survive; everything else is deleted through the OCI API, with a daily task, CLI, API, and MCP surface. |
| **Secrets at rest** | Secret values live in a Kubernetes Secret; env values are plaintext in the CR. Laravel Cloud encrypts; a self-hosted platform should too. |
| **Build isolation enforcement** | ADR-0003 calls it non-negotiable; today it is a rootless BuildKit pod, not a sandbox (no gVisor/Kata). |
| **Log retention** | Logs are searchable but never expire; drains now ship them externally. |
| **Error tracking** | Docs/04 says "use GlitchTip/Sentry instead"; no integration. |
| **Generated SDKs** | OpenAPI has 221 paths and `/docs` renders them; the client package is still a placeholder. |
| **Helm OCI publish + upgrade path** | `make install` advertises `oci://ghcr.io/stratus/charts`; nothing publishes it, and migrations on upgrade are unproven. |
| ~~**Community files**~~ | **Done (loop 406).** Contributing workflow, private security reporting with the threat model, and the Contributor Covenant. |

---

## 4. Release-scoped remainder

### v0.2 — Real environment
Done: worker/queue resources, scale-to-zero, scheduler resource + runs, Postgres
+ Valkey managed, env precedence/`${REF}`, health checks + rollback, deploy
hooks + webhooks, previews.

Remaining: **secrets encryption (libsodium/KMS)**, **`schedule:list`
capture**.

### v0.3 — Scale and polish
Done: autoscaling (HPA), scale-to-zero, managed queues + failed jobs, metrics
dashboard, RBAC + tokens + audit, OpenAPI + MCP, email notifications.

Remaining: **log search retention**, **log drains**, **error tracking**,
**tracing**, **Slack notifications**, **generated SDKs**.

### v1.0 — Multi-target
Remaining: **multi-cluster targets** (the `Cluster` trait is an
`UnconfiguredCluster` stub), **HA Postgres/PITR on multiple nodes**,
**external adapters** (RDS, ElastiCache, SQS, Neon, ECR), **bundled MySQL
operator**, **SSO**, **importers** (Laravel Cloud/Forge/Heroku — current import
is Stratus→Stratus), **Terraform provider + GitHub Action**, **security
hardening** (gVisor/Kata, cosign, SBOM).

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

1. ~~Private registry pull credentials~~ (done, loop 395).
2. ~~Registry retention / GC~~ (done, loop 396).
3. **Staged config diff** — pure control plane, L1 parity behavior.
4. ~~**Git-source build**~~ (done, loop 407): clone `repository`@branch in a Job, generated Dockerfile from a ConfigMap, ephemeral rootless BuildKit. Remaining polish: pin the resolved commit and reuse a build cache.
5. **GitHub connect** (OAuth, repo list, detection) — turns #4 into "push to deploy".
6. **Deploy-hook rate limiting** — small security loop.
7. **Publish workflow + multi-arch images** — needed before any install.
8. **First install on a real host** — the actual M1 gate.
9. ~~Log retention~~ (done, 409), then 10. ~~error tracking/tracing~~ (done, 402/405).
11. ~~MySQL external adapter~~ (external databases, loop 398), 12. bundled object storage.
13. SSO, 14. importers, 15. Terraform provider + GitHub Action.

---

## 7. Non-goals (do not count these as gaps)

No 300-app catalog, no general Docker/Compose panel, no CI system, no
billing/invoicing, no CDN/WAF network, no managed-Postgres reimplementation,
no customer-AWS provisioning in v1, no Windows/GPU/arbitrary manifests.
