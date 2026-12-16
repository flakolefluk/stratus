# Session performance and harness hygiene

> Measured **2026-12-07** on the Stratus dogfood machine (10 cores, 16 GB RAM,
> opencode 2.4.4 at the time, upgraded to 2.4.5 afterwards). This file explains
> why a long Stratus session slows down, how to measure it, what was fixed, and
> the standing rules that keep the next sessions fast.

## TL;DR

A Stratus session is slow for three different reasons, and they need different
fixes:

| Symptom | Cause | Fix |
| --- | --- | --- |
| Turns get slower over hours | Context grows; every request re-sends the whole history | Compaction, or a fresh session |
| UI feels heavy even at small context | Thousands of messages in one session (client loads/renders all of them) | Fresh session per pass |
| Random freezes during builds | Event stream stalls while the server's loop is starved | Leave CPU headroom (`-j`), keep disk free |
| Everything gets slower over days | `opencode.db` bloated with dead pages | `VACUUM` |
| Builds fail / machine swaps | Leftover `CARGO_TARGET_DIR`s from earlier loops | Delete `loop*` dirs every loop |

Context size and message count are **not** the same problem. Compaction fixes
the first; only a new session fixes the second.

## What was measured (loop 274 session)

Session `ses_dc75d034affeFcMohGQjapS653`, 274 loops, 16 hours old:

- **6,638 messages**, 6.6 MB of session payload, **10 chained compactions**.
- **Context:** 597,376 tokens before compaction, 34,719 on the first reply
  after, 43,888 at the end.
- **Turn latency:** the 30 turns before compaction were p50 30.3 s / p90
  129.9 s; the 30 after were p50 11.9 s / p90 69.0 s. Time to first token
  p50 3.7 s.
- **`opencode.db`:** 858 MB file with 134,472 free pages (550 MB dead) —
  i.e. 64% of the file was garbage from deleted/rewritten messages.
- **Temp dir:** 8.8 GB of stale cargo targets left by loops 186/194/199/233
  (2.3 + 1.7 + 2.8 + 2.0 GB). Disk was down to 5.4 GB free.
- **Log:** 26 MB spanning months; **1,947 "Event stream stalled"** events in
  one day (~1.5/min), each reconnecting in ~20 ms.
- **Version:** 2.4.4 at measurement, with 2.4.5 available.

### Why the token counter misleads right after compaction

The token number stored on a message is the prompt size of *that* request. The
compaction request itself is billed at the old size (597k), and the next reply
is the first small one (35k). Sampling in between shows the old number and
makes it look like compaction did nothing. **Always read the token curve in
`seq` order and look at the last completed reply**, not at the newest row.

## Diagnostic commands

Context curve and latency (read-only):

```sh
sqlite3 ~/.local/share/opencode/opencode.db \
  "select data from session_message where session_id='$OPENCODE_SESSION_ID' \
   and type='assistant' order by seq" |
python3 -c '
import sys, json
rows=[json.loads(l) for l in sys.stdin if l.strip()]
pts=[]
for d in rows:
    t, tok = d.get("time") or {}, d.get("tokens")
    if not tok or not t.get("completed"): continue
    pts.append((tok["input"]+tok["cache"]["read"]+tok["cache"]["write"],
                (t["completed"]-t["created"])/1000))
print("turns:", len(pts), "context:", f"{pts[-1][0]:,}")
for label, sl in (("first 30", pts[:30]), ("last 30", pts[-30:])):
    d=sorted(p[1] for p in sl)
    print(f"{label}: p50={d[len(d)//2]:.1f}s p90={d[int(len(d)*0.9)]:.1f}s")
'
```

Database health:

```sh
cd ~/.local/share/opencode
sqlite3 opencode.db "pragma page_count; pragma page_size; pragma freelist_count;"
ls -lh opencode.db          # file size
```

Dead-page ratio above ~20% is worth a `VACUUM` (safe, keeps all data, needs
~2× the live size in free disk while it runs):

```sh
sqlite3 opencode.db "pragma busy_timeout=30000; vacuum;"
sqlite3 opencode.db "pragma integrity_check;"
```

Temp-dir leak:

```sh
du -sh /private/var/folders/*/*/T/opencode/* 2>/dev/null | sort -h | tail
```

Anything named `loop*` there is a forgotten cargo target — delete it.

Stream stalls:

```sh
grep -c 'Event stream stalled' ~/.local/share/opencode/log/opencode.log
```

### Post-compaction pass (loops 417-440)

A fresh context after the loop-416 compaction shipped **62 loops** (417-478) in
about **4.2 hours**, measured from the session database:

| Metric | Value |
|---|---:|
| Loops | **62** |
| Wall time | **~2.4 h** |
| Per loop | **~6 min** |
| Context growth | **~715k tokens** (34k → 749k) |
| Context per hour | **~188k** |
| Output tokens | **220k** |
| Tool calls | **565** (104 min, ~72% of wall time) |
| Hung builds / stalls | **0** |

### Install/publish/typed-SDK pass (loops 498-531)

The pass continued from ~33k to ~472k context and shipped **17 loops**
(498-531):

| Metric | Value |
|---|---:|
| Loops | **34** |
| Context | **33k → 611k** |
| Tests | **370** (SDK 3) |
| SDK models | **23 models / 38 typed methods** |

It proved chart install/upgrade and migrations on the cluster, added Vault
Transit key unwrapping, explicit custom-role permissions and their CLI/MCP/
dashboard surfaces, `billing:read` and `audit:read` enforcement, admin gating
for global maintenance/observability endpoints, typed Rust SDK models, local
CycloneDX SBOM generation, local Helm OCI publish plus cosign signing, a local
CI runner (`make ci`), and an environment doctor (`make doctor`).

Build strategy: compile inside the Docker VM with the host cargo registry seeded
read-only (the external SSD is pathologically slow for Cargo), copy only the
finished Linux binary into a small image, and remove targets at the handoff.
`make ci` uses a temp target with `CARGO_PROFILE_DEV_DEBUG=0`; free-space checks
caught two close calls.

### Chart/permissions pass (loops 498-505)

A fresh session after compaction shipped **8 loops** (498-505) from ~33k to
~320k context:

| Metric | Value |
|---|---:|
| Loops | **8** |
| Context growth | **~287k tokens** (33k → 320k) |
| Tests added | **7** (permission catalog, app baseline, key unwrapping) |

This pass proved the chart install/upgrade path on the cluster (Linux images,
init-container migrations, `SERVER_HOST`, release-scoped names, checksum
rollouts), added Vault Transit key unwrapping with an explicit rustls provider,
gave custom roles explicit permission sets across API/CLI/MCP/dashboard,
gated audit access, and added CycloneDX SBOM generation. Builds used the Docker
VM with the host cargo registry as a seed; the external SSD is too slow for
Cargo and the shared target was removed at the handoff.

### Resumed pass (loops 479-497)

A fresh session resumed at ~150k context and shipped **19 loops** (479-497) in
about **3.2 hours**:

| Metric | Value |
|---|---:|
| Loops | **19** |
| Wall time | **~3.2 h** |
| Per loop | **~10 min** |
| Context growth | **~508k tokens** (150k → 658k) |
| Context per hour | **~159k** |
| Message count | kept short by batching docs with code pushes |

This pass added external Redis attachments, mounted sealing-key files, the full
built-in role set and named custom roles, SCIM users/groups/discovery/
replacement, SAML SP and IdP-initiated login with SLO and replay protection,
per-resource preview policies, organization-scoped tokens, and their CLI/MCP
surfaces. Each behavior loop was verified live against kind or a local stub.
The pass stopped at a coherent boundary below the 750k line because the
remaining candidates are large or environment-blocked.

The pass shipped secrets-at-rest rotation, the preview database policy, the S3
log sink and its retention, GitHub/GitLab/Bitbucket token + OAuth connection and
pickers, Forge/Heroku/Laravel Cloud import, OIDC SSO, shared BuildKit cache
(plus quota), a generated Rust client, and the deploy composite action. Each
loop was verified live against local provider stubs before its docs and commit.
CI was batched and checked at milestones; two intermediate runs caught a
software-crate workspace issue and nothing else.

### Bundled CNPG install (loop 633)

In-node pulls of `ghcr.io/cloudnative-pg/*` stalled for 20+ minutes while host
`docker pull` took ~1 minute, so the harness pulls on the host and loads into
kind. CNPG 1.31.0's CRDs exceed the client-side apply annotation limit; use
`kubectl apply --server-side --force-conflicts`. The first install surfaced a
real chart bug (bundled URL password), which is the point of the harness.

### Approvals in MCP, signed links, rotation overlap (loops 647-649)

- **647** added approval resources plus a `review_approvals` prompt (MCP-only
  build).
- **648** made emailed links usable without a dashboard session. The signed
  POSTs are CSRF-exempt because the HMAC is the capability; a public decision
  must redirect back to `/a/...`, not the dashboard, and it should name the
  channel (`approval-link`) since no session actor exists.
- **649** added rotation overlap. `Timestamp::is_past()` needs `Dates` and an
  application scope, so the testable seam is a pure `previous_valid_at(expires,
  now)`; the request path wraps it with `laravel::now()`.

Because disk was down to 4.7 GB, 648's redirect/attribution fix and all of 649
shared one control-plane release build, with both verified live in sequence.

### Fleet polish and handoff (loops 688-704)

- Usage metering gained environment/actor columns and filters; every new
  filter is exposed through CLI and MCP, and CSV twins track the JSON shapes.
- Two builds hit low host disk. The build target belongs on the SSD
  (`STRATUS_TARGET_DIR=/Volumes/PortableSSD/stratus-target`), and Docker image
  pruning recovered several GB when the host hit 700 MB.
- Keep verification scripts idempotent: leftover queued deployments block the
  next deploy, and leftover probe tokens show up in fleet expiry counts.
- Generated docs (interface reference, env index, changelog) are cheap and
  accurate; regenerate after adding endpoints/tools rather than hand-editing.

### Agent-fleet operations (loops 650-687)

- Usage attribution, series, spikes, and retention all work from the same
  hourly buckets; every CSV report has a JSON twin, and CLI/MCP share filters.
- Approval integrity hardened in three passes: confirm cannot bypass
  `require_approval`, action digests cover the body, and agent tokens cannot
  decide approvals. Verification scripts must send the same body on retry.
- A queued deployment left by a verification blocks later deploys (one active
  deployment per environment); always cancel queued test deployments.
- Tiered webhooks (approvals, budgets, spikes, token expiry) all share the
  retrying delivery log; the flaky listener is the quick way to prove retries.

### Client setup, org budgets, attribution (loops 644-646)

Three smaller loops closed the agent-fleet gaps:

- **644** `stratus mcp-config` renders per-client setup. Lesson: Cursor and
  OpenCode do not expand `${VAR}` in MCP JSON, so the snippet emits a `<token>`
  placeholder instead of something that looks like it works.
- **645** organization API budgets. `laravel::now()` returns a `ZonedDateTime`;
  budget math wants `Timestamp`, so convert with `.into()`. Changing a budget
  resets the window, which makes an exhausted organization recoverable.
- **646** client attribution: the same `X-Stratus-Client` value feeds the token
  row and the audit task-local, so one header covers both views.

Builds: one CLI build for 644 and one MCP/CLI/control-plane sequence for 645-646;
cold control-plane releases still dominate at ~10 minutes each.

### Approval notifications (loop 643)

Small slice: an audit `approval.requested` event for both kinds, an action
approval email, and a dashboard pending count. It surfaced an attribution bug:
the effect gate runs before the audit actor scope is installed, so action
approvals were recorded as `api`. The middleware now names the credential (user
email when bound, otherwise the token name) before creating the request.

### Action approvals (loop 641)

Built on the loop-640 approval record instead of a second mechanism: a token
flag turns the destructive gate's `428` into a `202` plus an approval id, and
the retry carries `X-Stratus-Approval`. Each probe needed its own application
because an approval is single-use and bound to the exact path.

Lesson: choose the execution semantics explicitly. Consuming an approval before
the handler runs gives at-most-once execution and a clear failure mode; replaying
a failed request needs a new approval.

### Digest-bound approvals (loop 640)

One control-plane, one CLI, and one MCP release build, then a throwaway
application/environment to exercise the flow. The deploy lock treats an
awaiting-approval deployment as in progress, so each probe had to be resolved
(approve then cancel, amend, reject, expire) before the next deploy.

Expiry was verified by moving `expires_at` into the past in Postgres and
running `approvals:expire`. The dashboard bundle is tracked in the repository,
so the new Inertia pages needed `npm run build` and the regenerated assets
committed with the loop.

Lesson: deciding a release is an approver action. The capability classifier
must require `admin` for `/approve` and `/reject`; otherwise a deploy-scoped
agent could release its own deployment.

### Capability scopes and budgets (loop 639)

One MCP, one CLI, and one control-plane release build (the three share a target
in sequence, then it is removed). The budget header arithmetic was tightened
mid-build; because the control-plane phase compiles last, the change landed in
the same build rather than forcing a restart.

Lesson: an update macro may mutate the model it writes, so compute "remaining"
from a value captured before the update instead of re-reading the field
afterwards.

### Control-plane effect policy (loop 638)

One control-plane release build plus one MCP build. The first control-plane
build was started before a late design fix (an agent could otherwise mint a
`human` token and skip its own gate), so it was killed and rebuilt — the
release target had to restart cold, which is the expensive part.

Lessons: decide the principal model before starting the release build. A
token-level `actor` plus a task-local lets the control plane gate agent
requests without touching the Go provider, the Terraform path, or the
dashboard. Native `dry_run` inputs still plan in their handlers; the gate only
synthesizes a plan when the endpoint has none.

### Agent-first start (loops 634-637)

Four loops in one pass: ADR-0010, remote MCP, MCP effect gates, and `/llms.txt`.
The MCP release builds take ~2 minutes; the control-plane build for the
discovery route dominated wall time (25+ minutes at the handoff).

Lessons: the MCP gate test exposed a design trap — the annotation pass adds
`confirm` to destructive schemas for discoverability, which then made
`tool_accepts_confirm` true and skipped stripping the synthetic argument. The
catalog now records which tools declared `confirm` before annotation. Also keep
the product framing explicit: Stratus is the substrate for external agents and
does not embed an agent of its own.

### Local install smoke test (loop 629)

The install harness needed Linux binaries; the `/tmp` release binaries are
macOS Mach-O and fail inside the image with an exec-format error. Building all
four in a `rust:1.100-bookworm` container with the target on the SSD took about
40 minutes cold (the control plane dominates). COPY also preserved the host's
`0700` mode, so the script now chmods staged files for the image's uid 1000.

### MySQL backups slice (loop 625)

Four release rebuilds: the first dump hit `PROCESS` denied for tablespace
metadata (fixed with `--no-tablespaces`), then the update handler still
classified `backup_schedule` as Postgres-only (schedule PATCH 422). Both were
caught by live checks, not tests.

### MySQL stats/users slice (loop 623)

Three release rebuilds: a paren error in the buffer-pool-hit expression, then
`CREATE USER` denied for `MYSQL_USER`, then root for activity/stats. Lesson:
the official MySQL image grants `MYSQL_USER` only DB-level privileges; user
management, `KILL`, and full `processlist` visibility need the in-pod root
password (`MYSQL_ROOT_PASSWORD`, currently the same generated secret).

### MySQL provisioning slice (loop 622)

One release build for the control plane and one for the operator, then a second
operator rebuild after the status port turned out to be hardcoded to 5432 (the
live probe caught it). Notes: the `mysql:8.4` image works on kind and the pod
reaches ready in about a minute after the image is cached; delete the local
Docker copy with `docker rmi mysql:8.4` after the loop if host disk is tight.

### ACME proof (loop 621)

Two release rebuilds (one for the transient-condition fix) and one cert-manager
upgrade. Notes for the next pass: Pebble images live at
`ghcr.io/letsencrypt/pebble` (there is no `letsencrypt/pebble` on Docker Hub);
cert-manager's HTTP-01 self-check cannot reach a kind-only host, so
`waitInsteadOfSelfCheck` is required; that solver field exists only in
cert-manager >= v1.21, and the dev cluster was upgraded from 1.16.2 to 1.21.3
in place (existing `stratus-ca` certificates stayed Ready).

### Cross-cluster telemetry follow-up (loop 620)

One release rebuild and one throwaway second cluster. The first attempt to
give the probe app a healthy image showed the config-staging behavior: a
`health_path` PATCH lands under `pending` and only applies on deploy, and the
deploy tried BuildKit, which was not running. The verification did not need a
healthy upstream — the gateway counts host requests for 502s too — so it
proceeded against the routed-but-unready environment.

### Multi-cluster pass (loops 610-619)

A single session after the loop-609 compaction completed multi-cluster:

- **Loops:** 10 (610-619), starting at ~38k context, ending at ~554k.
- **Tests:** 272 control-plane (413 total) unchanged; 281 MCP tools; client
  233 models / 344 methods.
- **Shipped:** app cluster routing, Terraform `cluster`, managed resources,
  Reverb/previews/org secrets, same-cluster edge, a real second kind cluster,
  the per-cluster gateway chart, remote-edge TLS sync, a Calico egress proof,
  and edge-aware cluster health.
- **Builds:** roughly one release build per loop (some loops needed two or
  three after fixes); always one binary per shared target, copied to `/tmp`,
  then the target removed. CI ran with its target on the external SSD.

Lessons recorded this pass: irreversible copy problems aside, replacing a
long-running `/tmp` binary can produce a SIGKILL-on-launch file (fix: copy to
a new inode), the dev control plane follows the ambient kube context (pin it),
and Siren's image unpacks to ~3 GB (too big for a tight Docker VM; use small
images for cross-cluster tests). Disk ended at ~6.4 GB with all test clusters
deleted.

### Edge-aware cluster health (loop 619)

Small follow-up: cluster health probes the registered gateway. Verified by
scaling the remote gateway down. One rebuild; no other infrastructure.

### Egress proof on Calico (loop 618)

Closed the loop-600 gap with a throwaway Calico cluster. Pulling Calico images
took a few minutes and the environment was deleted afterwards. No code change;
the only caveat is that a real metadata endpoint is needed to test the CIDR
exception end to end.

### Remote-edge TLS sync (loop 617)

Replicated gateway TLS material to registered edges. The first e2e attempt
silently copied nothing because the control plane's `Client::try_default()`
followed the shell's current kube context, which the test had switched to the
second cluster; pinning the context back fixed it. Documented as a dev-stack
rule. Two control-plane rebuilds were needed (the cert-manager trigger and a
namespace-ownership fix).

### Per-cluster edge gateway (loop 616)

Added the remote edge gateway: a `gateway_url` on cluster registrations, route
metadata, and a standalone Helm chart. Verified with a second kind cluster by
serving a routed app through the remote gateway (local gateway 404s the same
host). The control-plane binary briefly refused to start after the rebuild
(SIGKILL at launch, even `--version`); copying it to a new inode fixed it, a
macOS quirk worth remembering when replacing a long-running binary in /tmp.

### Real second cluster (loop 615)

Created a second kind cluster and proved cross-cluster routing. The first
attempt to pull the full Siren image filled the Docker VM (disk dropped to
~900 MB); the cluster was deleted immediately, dangling targets pruned, and
the proof re-run with a small non-root web image. Lesson: the image unpack,
not the compressed size, is what matters on a tight disk; ~3 GB unpacked for
Siren. Disk ended at 7.8 GB after cleanup.

### Routed edge proof (loop 614)

Finished the multi-cluster pass by proving the dogfood app on a routed
namespace: managed database, environment with the resource linked, routed
migrations and seed, and `/siren` 200 through the gateway. One release build
plus a fix for the route table's local-only listing.

### Multi-cluster Reverb/previews/secrets (loop 613)

A third slice in the same session finished the namespace story: org-secret
replication, routed Reverb, and routed previews. Two release builds were
needed (the initial slice and the org-secret replace-semantics fix), plus one
confirmation build; the shared target stayed on the internal disk and was
removed after each build.

### Multi-cluster managed resources (loop 612)

A second pass in the same session routed managed resources after deploy
routing. The refactor touched ~100 call sites across six handlers and a dozen
services; the shared `ResourceScope` plus `ResourceScope::locate` kept the
per-handler change small. Three release builds were needed (initial, the
backup-Job cascade fix, and a final confirmation), each a single binary in the
shared target with the target removed afterwards. Disk stayed between 4.2 GB
and 8.0 GB free; the CI target lives on the external SSD.

### Multi-cluster routing (loop 610)

The first loop after the loop-609 compaction resumed at **~38k context**, ran
the resume checklist, and shipped deploy routing in one pass. Two release
builds were needed (the second for a 422 message wording fix); each was a
single binary in the shared `STRATUS_TARGET_DIR` with `CARGO_INCREMENTAL=0`,
copied to `/tmp`, with the target deleted afterwards. Disk stayed between
5.9 GB and 8.6 GB free. `make ci` had drifted since loops 599-609 (fmt plus
clippy warnings); repairing it was part of this loop, and the shared CI target
lived on the external SSD to keep the internal disk untouched.

### Provider / multi-cluster pass (loops 597-609)

A fresh session after the loop-596 compaction resumed at **~47k context** and
shipped **13 loops** (597-609), ending at **~648k**. Everything was verified
live except the provider release workflow (Actions is on a free tier and
cannot run).

| Metric | Value |
|---|---:|
| Loops | **13** |
| Context growth | **~600k** (47k → 648k) |
| Tests | **410** Rust + 6 Go provider tests + 2 provider acceptance tests |
| MCP tools | **281** |
| Wall time | ~7 h, slowed by two cold rebuilds and one disk-full OrbStack stop |

Shipped: BuildKit under gVisor, tenant token/resource hardening, ECR token
refresh, opt-in egress policies, a Go Terraform provider (six resources, three
data sources, import, release script, SBOM coverage), an SQS queue backend, a
digest-pinned image policy, and the multi-cluster registry.

Disk: the first release rebuild filled the Data volume (99%) and stopped
OrbStack. Moving the dev Zot registry to the external SSD freed ~4.4 GB in the
VM and brought the host from **3.1 GB to 8.4 GB** free. Build discipline from
here: one binary per target, copy it to `/tmp`, delete the target before the
next build; check `df -h /` before every build, not only when the watchdog
warns.

### Speed after the watchdog (loops 413-416)

After the 2026-12-09 stall, the watchdog, warm target, batched CI, and disk
preflight changed the throughput measured from the session DB:

| Metric | Dec 9 (407-412) | 413-416 round |
|---|---:|---:|
| Active wall time | ~5.5 h | **~50 min** |
| Loops shipped | 6 | **4 + CI fix** |
| Per loop | ~55 min | **~12.5 min** |
| Context growth/hour | ~34k | **~136k** |
| Output tokens/hour | ~23k | **~54k** |
| Dead time | 5 h 19 m hung build | **0** |

The round's tool time was 41 min of 50 (83% utilization); the only long call
was a 296 s target cleanup. The next ~2.5-3 h at that density would reach the
75% context limit; the next candidate (database settings encryption) is larger
than a single small loop.

### Pass after the second compaction (loops 395-416)

A fresh session shipped **22 loops** (395-416) on top of the 350-loop handoff:
private registry pull credentials, registry retention/GC, staged domain
changes, external Postgres/MySQL attachment, bundled SeaweedFS object storage,
preview comments edited in place, `schedule:list` plus scheduler-run proof,
OTLP tracing, staged deploy commands applying to their own release, command-Job
cleanup, Sentry error tracking, community files, git-source builds in an
in-cluster Job, encrypted deployment snapshots, retained environment logs,
commit-pinned git builds, commit-pinned deploy hooks, the dashboard archive
panel, archive search, NDJSON log export, sealed CR variables, and the
dashboard commit field. Tests **319**, MCP **238 tools**. The 2026-12-09
stall (5 h 19 m on a stale cargo lock) is documented in `docs/08`; long builds
now run through `scripts/build-watchdog.py`. The 395-407 pass reached
~3,300 messages before its first compaction and resumed in a fresh session for
loop 407; the pass then continued to ~3,800 messages and was closed deliberately
after loop 416, again confirming the message-count rule. The git build
uses an ephemeral rootless BuildKit daemon inside the Job; BuildKit git
contexts cannot carry the generated Dockerfile.

### Pass after compaction (loops 297-394)

A fresh session resumed from the 617k checkpoint and shipped **98 loops**
(297-394) in one pass, ending at **~590k context / 2,799 messages** with tests
**282/282**, MCP **229 tools**, and **~13 GB host / 11.9 GB kind VM** free at
the end of the last loop. Highlights: managed-resource idempotency,
resource lifecycle audit and timelines, system audit actors, idempotency-key
and per-organization retention, audit webhook actor filters/redelivery/history,
token expiry and staleness alerts, domain verification (automatic, lifecycle,
email, stalled, check times), deployment approval reminders, organization
activity, and a broad CSV export surface with dashboard links and OpenAPI
coverage. Loop 350 rebuilt the gateway image (Docker Hub pulls had recovered)
and added `www.`→apex 308 redirects, verified end-to-end. Loop 351 restored
buildctl + a rootless BuildKit + Zot and ran the full Siren build through the
control plane (npm + cargo → Zot → rollout); it surfaced a missing bind-address
ENV in the generated Dockerfile, now fixed and verified with the env vars
removed. A full rebake (`sha256:3a26a305…`) runs on staging. Every loop was built,
verified live on kind, documented, and committed; loop target dirs were removed
each time. Loops 351-368 added the full Siren BuildKit build and runtime deploy
defaults, managed Reverb (provisioning, lifecycle, unique hosts, Pusher
variables, allowed origins, export/import, ADR-0006), public deploy hooks, and
gateway cache purge, per-tag cache purging, and a status-verified feature-gap
inventory (`docs/10`). Pushes are now batched per milestone to conserve CI
minutes. One incident: `crictl rmi --prune` removed `siren:linux` while
production/PR 7 were scaled to zero, breaking wake; re-tagging the image from
`siren:manual-180` restored it (documented in `docs/08`). Remaining work is
environment-blocked or larger architecture work (see `docs/08-current-state.md`).

### Pass 275-296 (same day)

The next pass shipped 22 loops in one session (275-296), ending at **617k
context** with tests **201/201**, MCP **213 tools**, and **11 GB** free. Loop
target dirs were removed at the end of every loop; the handoff is
`docs/08-current-state.md`. This is the first pass that stopped on request
before the 750k rule, with the checkpoint written and committed.

## Fixes applied on 2026-12-07

- Deleted the four stale `loop*` target dirs: **8.8 GB** reclaimed, disk
  **5.4 → 14 GB** free.
- `VACUUM` on `opencode.db`: **858 → 290 MB**, 0 free pages, integrity ok.
- Compaction was verified working (597k → 35k tokens).
- Log archived to `~/.local/share/opencode/log/opencode-2026-12-07.log`
  (26 MB); a fresh `opencode.log` was started and opencode reopened it
  immediately.

## Ralph mode: one fresh session per loop

`scripts/ralph.sh` turns the "one session per pass" rule into one session per
**loop**. Each iteration starts with an empty context, reads the handoff in
`docs/08-current-state.md`, ships one candidate, commits, and exits; the
repository is the only state that crosses the boundary.

```sh
scripts/ralph.sh              # 5 iterations, 3600s each
scripts/ralph.sh 10 2700      # 10 iterations, 45-minute cap each
scripts/ralph.sh --for 1h     # as many iterations as fit in one hour
```

- **`--for` runs until a wall-clock deadline**, not a fixed count. Duration
  accepts `1h`, `90m`, `1h30m`, or raw seconds. The deadline only gates
  **starting** new iterations: a loop already running is never killed for the
  deadline, it finishes and the harness then stops, so a run can overshoot by
  up to one iteration cap. `RALPH_MIN_REMAINING` (default 0) optionally leaves
  a buffer before the deadline.
- **Timeout: 3600 seconds (60 minutes) per iteration by default.** The cap is
  still enforced per iteration; it is the second positional argument,
  `--timeout`, or `RALPH_TIMEOUT`.
- Long-lived services must be started detached (`nohup ... >log 2>&1 &`).
  If an iteration launches the control plane, port-forwards, MCP, or the
  operator via the shell tool's background mode, `opencode run` waits for
  those jobs at the end of the turn and the iteration hangs until its timeout.
- The prompt tells the agent how many minutes it has, so it commits at a clean
  boundary instead of being cut off mid-edit.
- macOS has no GNU `timeout`, so the script uses a small Python wrapper: it
  starts opencode in its own process group and sends SIGTERM, then SIGKILL.
  Killing the client can leave the background server finishing a turn, so
  check the session list if a timed-out iteration still looks busy.
- Stops on: dirty tree at start, no commit from an iteration, non-zero exit,
  timeout, or a `.ralph-stop` file (create it to stop between iterations).
- If every candidate is blocked, the prompt tells the agent to edit nothing
  and reply with the single line `NO_UNBLOCKED_CANDIDATES`; the harness then
  exits 0 cleanly and leaves the tree untouched. Detection checks only a
  standalone sentinel in the last five non-empty lines of the log — docs/08
  and the prompt themselves mention the string, so a whole-log scan would
  stop every normal iteration. A no-commit iteration without that sentinel is
  still a failure (exit 1).
- `RALPH_PUSH=1` pushes after the last successful iteration; leave it unset
  for overnight runs.
- Logs land in `$TMPDIR/stratus-ralph-<timestamp>/loop-N.log`.

Ralph mode keeps context flat, so the 750k stop line does not apply. It does
not reduce per-turn reasoning tokens; it bounds the session and keeps late
loops coherent.

## Standing rules

1. **One session per pass.** Start each pass in a fresh session; the handoff in
   `docs/08-current-state.md` is the only state that needs to cross the
   boundary. Do not run 200+ loops in one session again.
2. **Clean the target dir every loop.** `CARGO_TARGET_DIR` under the session
   temp dir is correct, but it must be removed at the end of the loop. This is
   loop step 7, not an optional tidy-up.
3. **Keep 10 GB free.** Below that, macOS starts swapping and both builds and
   the harness get slower.
4. **Batch tool calls.** Prefer one shell command that does several related
   things over five small ones: every call is a model round trip (p50 ~12 s).
5. **Filter output.** `| grep -E '^error|Finished'`, `| tail -2`,
   `| wc -l`. Full logs and whole-file dumps stay in the tool result and get
   re-sent forever.
6. **Leave CPU headroom.** Build with `-j 6` on the 10-core machine while the
   harness runs; saturating all cores starves the event loop and triggers
   stream stalls during long builds.
7. **Watch the message count, not just tokens.** Past ~3,000 messages, plan a
   new session at the next loop boundary.
8. **Batch pushes to save CI minutes.** Push a finished loop (code + its
   docs), not every commit. Docs-only commits wait for the next code push;
   do not re-run CI just to validate prose.

## Future improvements

Harness and workflow:

- ~~Update to opencode 2.4.5+~~ — done 2026-12-07 (2.4.4 → 2.4.5 via
  `opencode upgrade`).
- Rotate `~/.local/share/opencode/log/opencode.log` monthly; archive rather
  than delete when investigating stalls.
- Re-run `VACUUM` when the dead-page ratio passes 20%, or after deleting old
  sessions.
- If the DB passes ~500 MB again, prune finished sessions (each one is
  independent; only the active session matters).
- Investigate the 1,947/day stream stalls properly: they correlate with long
  idle periods during tool calls. If they persist on 2.4.5 with CPU headroom,
  report upstream with the reconnect log lines.

Product work (see `docs/08-current-state.md` → **Next loop candidates**):

- Multi-node/HA validation (blocked on a multi-node cluster).

### Fleet load rehearsal concurrency lesson (loop 763)

The load rehearsal paid for itself on the first live run: concurrent requests
on one token lost budget increments and raced usage buckets into duplicate
rows. Each request did a read-modify-write of token counters and metered with
"lookup, then create or update". The fixes are small but structural — lock
the token row in a transaction for admission and upsert usage buckets on a
unique `(token_id, client, period_start)` index. When adding new per-request
counters, assume concurrent requests for the same row and use a transaction
lock or atomic update from the start.
