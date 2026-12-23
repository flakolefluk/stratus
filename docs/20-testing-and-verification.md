# Testing and verification guide

> How Stratus proves a loop. Unit tests alone are not acceptance; every loop
> also runs against the live kind cluster and records the result in
> `docs/07-m1-cluster-validation.md`.

## 1. Test layers

| Layer | Location | What it proves |
| --- | --- | --- |
| Domain | `crates/domain` | State machines, env parsing/masking, autoscale decisions, digest rules |
| Control plane unit | `apps/control-plane/src/**/tests` | Pure helpers: slug rules, effect classification, token scopes/budgets, approval digests/signatures, usage math, IP/client patterns, retention predicates |
| Control plane feature | inline `#[tokio::test]` handlers with a test database | HTTP routes, policies, validation, pagination, CSV, webhooks with fakes |
| Operator | `services/operator` | CRD reconciliation into Deployments/Services/PVCs/CronJobs, scale-to-zero, canaries |
| Gateway | `services/gateway` | Routing, TLS metadata, auth, cache, rate limit, bodies, WebSocket handshake/fan-out |
| CLI | `apps/cli` | Command decoding, approval-required messages, `.stratus` config |
| MCP | `apps/mcp` | Protocol responses, profiles, effect gates, resources, prompts |
| Client | `packages/api-client/rust` | Generated models/methods against a mock server |

Counts at the end of the fleet pass: **305 control-plane + 31 operator (456)**,
gateway 47, domain 37, MCP 7, CLI 5, client 5.

## 2. Conventions

- One model per file with its enums/policy/factory; handlers resource-oriented.
- Tests use the installed framework's helpers, not raw SQL. Use factories and
  `queue::fake`/subsystem fakes; assert the side effect that matters.
- `laravel::now()` requires an application scope. In unit tests use
  `Timestamp::from_second(...)`; expose pure helpers for time-dependent rules
  (for example `previous_valid_at`, `window_expired`, `should_alert`) and test
  those.
- Approval/digest tests construct models directly when possible; remember the
  hidden `__connection: Default::default()` field added by `#[model]`.
- Every platform service needs a conformance test (worker, scheduler, queue,
  cache, database, bucket, route, TLS, backup, usage, audit, webhooks).

## 3. Live loop harness

1. **Orient:** read `docs/08-current-state.md`; `kubectl get pods`; check host
   processes and `df -h /`.
2. **Build:** one binary per `STRATUS_TARGET_DIR`, `CARGO_INCREMENTAL=0`, via
   `scripts/build-watchdog.py` (it checks disk, clears stale locks, enforces a
   timeout). Keep runnable binaries in `/tmp` (`stratus-control-plane`,
   `stratus-operator`, `stratus-cli`, `stratus-mcp`).
3. **Migrate/restart:** migrations use the new control-plane binary with the dev
   env (`/tmp/migrate-*.sh` derives from `/tmp/start-cp-keyfile.sh`); restart
   the control plane from `apps/control-plane` and restart MCP with
   `STRATUS_API_URL=http://127.0.0.1:8000 /tmp/stratus-mcp --http 127.0.0.1:8081`.
4. **Probe:** use `curl` with `Authorization: Bearer $(cat /tmp/stratus-token)`,
   the CLI/MCP, and the dashboard session (`stratus-dev` / password; CSRF from
   the login page) as appropriate.
5. **Accept:** throwaway resources only; clean CRs, Jobs, PVCs, Secrets, probe
   tokens, approvals, and usage rows. Cancel queued test deployments (one active
   deployment per environment blocks the next).
6. **Record:** append the loop section to docs/07, update loop lists/handoff in
   docs/08, and note build/perf lessons in docs/09.
7. **Gate:** `make ci` (SSD target, skip disk check when needed) and
   `make doctor`; push at a milestone, not every commit.

## 4. Fakes and fixtures

- Queues: `queue::fake` and assert pushed jobs; run jobs directly for behavior.
- Mail: log mailer; assert audit rows rather than SMTP.
- Kubernetes: `ResourceTarget`/fake API for unit tests; the operator uses
  `kube::fake` where possible.
- Webhooks: a local Python HTTP listener on `127.0.0.1:8099`; variants for
  success (`approval_hook.py`) and retry (`flaky_hook.py`, 500/500/200).
- Dashboard: cookie jar plus CSRF token; Inertia props are in `data-page` but
  the HTML is client-rendered, so grep props or inspect the built bundle for
  UI-only changes.
- Approval flows: agent token with `require_approval`, a destructive call, a
  human approve, then retry with `--approval`/`_approval`; assert
  `approved` + consumed and the `approval.consumed` audit row.

## 5. Common failures

| Symptom | Cause | Fix |
| --- | --- | --- |
| `make ci` diff in `packages/api-client/rust/src/lib.rs` | Generated client not regenerated/formatted before commit | `python3 packages/api-client/generate-rust.py`, `cargo fmt --manifest-path packages/api-client/rust/Cargo.toml`, commit |
| clippy `collapsible_if`, `needless_borrow`, clone-on-copy | Style drift | Collapse/borrow; `Timestamp` is `Copy` |
| `laravel::now()` panic in a unit test | No app scope | Use `Timestamp::from_second` or a pure helper |
| 401 “missing bearer token” from CLI/MCP | `STRATUS_TOKEN` empty or shell variable typo | Re-export from `/tmp/stratus-token` or the token JSON |
| 403 `client_not_allowed` / `token_ip_not_allowed` | Pins active | Send the pinned header or call from the pinned address |
| 409 “deployment still queued” | Leftover test deployment | Cancel it (`POST /deployments/{id}/cancel`) |
| Usage totals off by a few | The reading request is metered | Expect small deltas, or compare before/after |
| Webhook not received | No `notification_url`, client filter, or org resolution | Test with `org-webhook-test`, inspect `/notifications` |
| `No space left on device` | Cargo target/temp/caches on the host | Use the SSD target, prune Docker images, remove stale targets |
| CI hangs on a stale target lock | Dead cargo/rustc holding the lock | Kill stale processes; let the watchdog clear it |

## 6. Committed gates

- `make test` — workspace tests.
- `make ci` — fmt, clippy `-D warnings`, tests, generated client diff, chart
  lint/template, shell checks, SBOM, secret scan, secrets.
- `scripts/check-action-pins.py` — offline check that every remote GitHub
  Action reference is pinned to a full commit SHA with a version comment
  (wired into `make ci` and CI; cases tested in
  `scripts/test-release-publishing.py`).
- `scripts/vuln-gate.py` — offline vulnerability policy gate for Trivy JSON
  reports (`scripts/vulnerability-policy.json`): CRITICAL always blocks, HIGH
  blocks when a fix exists, MEDIUM/LOW/UNKNOWN are reported, exceptions need a
  package, justification, and <=90-day expiry, and malformed input fails
  closed. Runs in `make ci`/CI (`--check-policy` + tests) and after every
  Trivy scan of repository dependencies (CI) and pushed image digests
  (Images/Release); workflow wiring is asserted in
  `scripts/test-vuln-gate.py` and `scripts/test-release-publishing.py`.
- `scripts/ghcr-legacy-cleanup.py` — plan-first GHCR version cleanup via the
  GitHub Packages API with two guarded targets. `plan`/`apply
  --confirm-delete-legacy` retire legacy runtime `0.1.0`/short-`sha-*`
  versions and never query base-image packages (`stratus/rust`,
  `stratus/php`); protects `main`, full 40-char `sha-*` tags, and versions
  matching local `vX.Y.Z` release tags. `plan-base`/`apply-base
  --confirm-retire-bookworm-base-tags` retire superseded bookworm base tags
  from `stratus/rust` and `stratus/php` only when every tag is allowlisted
  (`X.Y[-fpm|-octane]-bookworm` or `buildcache-*-bookworm-{amd64,arm64}`),
  keeping current trixie tags, shared buildcache tags, signatures/
  attestations, untagged versions, and unknown tags. The `ghcr-cleanup.yml`
  `workflow_dispatch` job selects `target` (`runtime-legacy` or
  `bookworm-base-tags`), defaults to the read-only plan, and requires
  `apply=true` + the target's typed confirmation phrase; offline tests in
  `scripts/test-ghcr-cleanup.py` cover planning, release/base protection,
  allowlist classification, pagination, auth errors, apply guards, and
  workflow assertions.
- `scripts/test-release-publishing.py` — offline CI checks for release
  publishing, keyless signing/attestation, action pins, runtime-spec base-image
  manifest keys, and the `images.yml` `changes` selector. It executes the
  workflow's selection logic against temporary git repositories for explicit
  `images` targets, `all`, `force_all`, default HEAD-commit detection, push
  diffs, and invalid selectors (loops 842/843). Control-plane unit tests cover
  release-manifest base-image pin parsing (all six keys, suffix/reference
  validation, fail-closed errors), Rust/PHP/Go pin resolution, and explicit
  registry override precedence (loops 843/874).
- `make secret-scan` — offline scan for committed credentials (writes a
  redacted `dist/secret-scan.json` and fails on findings).
- `make docs-check` — offline docs-site tests plus a reproducible build that
  checks every page, internal link, anchor, and deterministic archive.
- `make chart-publish` — packages the chart with the versioned docs site,
  SBOM, secret scan, release manifest, `SHA256SUMS`, and a release bundle,
  pushes and reads it back, and records `dist/chart-digest.txt`.
- `make chart-sign` / `scripts/cosign-release.sh` — signs, attests, and
  verifies a published chart or image with a local key or keyless (CI signs
  every pushed image and chart keyless, attests its CycloneDX SBOM, and
  verifies each signature/attestation; offline tests are in
  `scripts/test-release-publishing.py`).
- `make ghcr-rehearsal` — resolves and cosign-verifies the published GHCR
  chart/image digests, installs the signed OCI chart pinned by digest on kind,
  checks health and smoke-runs operator/wake-proxy images, then cleans up
  (offline test: `scripts/test-ghcr-rehearsal.py`).
- `make upgrade-rehearsal` — installs the published `v0.1.0` OCI chart and
  digest-pinned images (or `STRATUS_UPGRADE_V01_SOURCE=local`), seeds data,
  drills backup/restore, upgrades a 0.5.0 chart copy through no-op and pending
  migration phases with rollback checks, then cleans up (offline test:
  `scripts/test-upgrade-rehearsal.py`).
- `make doctor` — cluster/control-plane contract checks.
- `make install-local` — local-image second-release smoke test (needs the Linux
  binaries on the SSD).

## 7. What a good loop record contains

The loop number, what shipped, the exact commands sent, the observed output
(statuses, ids, counts), the tests added/updated, the migration name, and any
cleanup performed. If a loop changes behavior, name the compatibility break in
`docs/18-release-notes.md`.
