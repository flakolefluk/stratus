# Stratus — Laravel Open Cloud

A self-hosted, open-source Laravel Cloud built in **Laravel Rust**. Environments, previews, managed resources, scale-to-zero, CLI/API/MCP — on Kubernetes you own.

## Status

- **Planning / M0.** No production code yet.
- **v0.1 supports Laravel Rust applications only.** No PHP runtime in v0.1.
- **Siren** (`../laravel-rust`) is the first tenant app and the M1 acceptance target.
- Apache-2.0.

## Repository Layout

- `apps/control-plane/` — Laravel Rust application: HTTP, Inertia + React UI, JSON:API, jobs, scheduler.
- `apps/cli/` — Rust CLI (`clap`), command surface mirroring Laravel Cloud's CLI.
- `apps/mcp/` — Rust MCP server over the control-plane API.
- `services/operator/` — Rust Kubernetes operator (`kube-rs`): reconciles CRDs into Deployments, Services, PVCs.
- `services/gateway/` — Rust edge proxy (`axum`/`hyper`): host routing, TLS integration, wake proxy, cache, rate limits.
- `services/resource-manager/` — Rust DB/cache lifecycle and backup jobs.
- `packages/runtime-specs/` — YAML specs per runtime/framework (v0.1: `laravel-rust.yaml`).
- `packages/api-client/` — generated Rust/TS clients from OpenAPI (placeholder today).
- `packages/terraform-provider/` — Go Terraform provider speaking the plugin
  protocol over the control-plane API (ADR-0009; Go only lives here).
- `deploy/helm/` — primary install: Kubernetes chart + CRDs.
- `deploy/install/` — one-command k3s installer.
- `deploy/compose/` — local dev dependencies only (Postgres, Valkey, registry).
- `deploy/images/` — base images (v0.1: Rust; later PHP, Node, Python, Ruby, Go).
- `docs/` — teardown, plan, ADRs, dogfood contract.
- `.agents/skills/` — Laravel Rust skills copied from the Siren project.

## Commands

```sh
# Rust
cargo fmt --check
cargo clippy --all-targets
cargo test

# Long build with disk/stale-lock watchdog (use for release binaries)
python3 scripts/build-watchdog.py --timeout 1200 -- \
  cargo build --release --manifest-path apps/control-plane/Cargo.toml

# Frontend (inside apps/control-plane)
npm run types:check
npm run check
npm run build

# Local stack
make dev          # control plane + operator against the local dev cluster
make dev-stop     # stop what `make dev` started
```

Use the `laravel` CLI for app commands (`laravel route:list`, `laravel migrate`) or `cargo run -- <command>` when the CLI is not installed.

## Skills

Load the relevant skill under `.agents/skills/` when working on these areas:

- `writing-laravel-rust-apps` — locating version-matched framework docs, application structure, resource handlers, action functions, Rust style.
- `database-and-models` — models, typed queries, relationships, forward-only migrations, schema builder, factories.
- `validation-and-input` — typed request bodies (`Valid<T>`), query structs (`Query<T>`), authorization hooks, custom rules.
- `auth-and-authorization` — session/request auth, auth pages, `#[policy]` structs, permission checks.
- `queues-and-workflows` — queued jobs, durable workflows, events, listeners, scheduled tasks.
- `testing-laravel-rust-apps` — feature tests, database/factory/seeder setup, faking subsystems, testing jobs and scheduled code.
- `inertia-frontend` — Inertia v3 + React + TypeScript pages, forms, shared props, Vite Plus assets.

Always consult the installed framework docs for the exact `laravel-rust` version before using or changing an API. Never guess from Laravel PHP or another Rust framework. Locate them with:

```sh
.agents/skills/writing-laravel-rust-apps/scripts/docs-path.sh
```

Then start at `<docs>/documentation.md`.

## Conventions

- **Laravel Rust everywhere.** Control plane, CLI, MCP, operator, gateway, and resource manager are Rust. Do not introduce PHP, Node services, or a second backend language.
- **Laravel conventions inside the app.** Resource-oriented handlers (`index`, `show`, `create`, `store`, `edit`, `update`, `destroy`), action functions for domain operations, policies in model files, thin console callbacks.
- **Match siblings first.** Read nearby handlers/models/tests and follow the established pattern instead of inventing a second way.
- **Domain by default.** Organize by domain (`src/models`, `src/actions`, `src/workflows`, `src/http/handlers`, `src/services`). Keep a model, its enums, policy, and factory in one file. Split modules when responsibilities diverge, not at a line count.
- **Expressive, direct Rust.** Clear domain names, short cohesive functions, shallow structure, early returns, `?`. No speculative repositories, manager wrappers, or trait layers.
- **Batch pushes.** CI minutes are limited: push at a milestone (a finished
  loop with its docs), not after every commit. Docs-only commits ride along
  with the next code push. Check the run once at the milestone; do not block
  every loop waiting for CI.
- **Tests are the proof.** Feature tests for HTTP behavior, direct tests for jobs/workflows/scheduled logic, subsystem fakes (`queue::fake`, etc.). Every platform service needs a conformance test.
- **ADR for irreversible decisions.** `docs/adr/`. Update or supersede rather than silently contradicting an old ADR.
- **No untrusted code on the control plane.** Builds and tenant workloads run only in isolated pods/VMs. See ADR-0003.
- **v0.1 is Laravel Rust only.** Do not add PHP/Node/Python runtime support until the Laravel Rust path is proven with Siren.
- **Siren is the fixture.** If a change breaks the Siren E2E scenario in `docs/05-dogfood-siren.md`, it is not done.

## Working in loops

This project advances in short vertical loops. Unless the user says stop, keep
taking the next highest-value item and finish it end-to-end.

Each loop:

1. **Orient** — read `docs/08-current-state.md` first. Check `kubectl get pods`,
   the host processes, and `df -h /`. Free disk before large builds.
2. **Pick one slice** — a user-visible capability, not a refactor. Prefer
   closing an M1 gap or finishing a stub. Keep it small enough to verify live.
3. **Implement** — follow the conventions below and match sibling code.
4. **Build the real binary** — `cargo test` does not rebuild `bin` targets.
   Run `python3 scripts/build-watchdog.py -- cargo build …` before restarting
   the control plane or operator. The wrapper checks free space, clears a
   stale target lock, and kills a build that exceeds its timeout instead of
   letting the session hang.
5. **Verify against kind** — use curl, kubectl, CLI, and MCP. Unit tests alone
   are not acceptance. Use throwaway resources and clean them up.
6. **Update docs in the same loop** — `README.md`, `docs/06`, `docs/07`,
   `docs/08`, OpenAPI, CRD YAML, CLI/MCP READMEs, and test counts.
7. **Clean up** — delete test CRs, Jobs, PVCs, Secrets; remove temp build
   targets; confirm disk and the Siren URLs.
8. **Close the loop** — summarize what shipped, verification output, test
   counts, disk, and the next candidate.

### Context budget

Check context usage **before** starting a loop, not after a failure. OpenCode
records every request's tokens in its local SQLite DB:

```sh
sqlite3 ~/.local/share/opencode/opencode.db \
  "select data from session_message where session_id='$OPENCODE_SESSION_ID'" |
python3 -c '
import sys, json
ctx = [d["tokens"]["input"] + d["tokens"]["cache"]["read"] + d["tokens"]["cache"]["write"]
       for d in map(json.loads, filter(str.strip, sys.stdin)) if d.get("tokens")]
print(f"context: {ctx[-1]:,} tokens")'
```

The model window for the default agent is **1,000,000 tokens**. The **75% stop
line is 750,000 tokens** — 750,000 is already the 75% mark, so do **not** take
75% of 750,000 (that gives 562,500 and stops far too early). The counter reports
the last completed request, so treat it as a lower bound. Right after a
compaction it still shows the pre-compaction number until the next reply
completes; read the curve in `seq` order, not the newest row.

Also watch the **message count**. Past ~3,000 messages the client is slow to
load and render even when the context is small, and only a new session fixes
that. See `docs/09-session-performance.md`.

- **One session per pass.** Start each pass in a fresh session; the handoff in
  `docs/08-current-state.md` is the only state that crosses the boundary.
- **Under 750,000** — start the next loop.
- **At or over 750,000** — do not start another loop:
  1. Stop looping and prepare for compaction: write in-flight work, verification
     status, disk, and the next candidate to `docs/08-current-state.md`.
  2. Compact if the harness gives you a compaction action, then re-read
     `docs/08-current-state.md` and resume looping.
  3. If you cannot compact yourself, stop after the prep and tell the user to
     run compaction. Do not start new work until they confirm.

Disk discipline (the machine is tight):

- Reuse one `CARGO_TARGET_DIR` (`STRATUS_TARGET_DIR`) across loops while it
  fits; the watchdog defaults to `<temp>/opencode/stratus-target`. Remove it
  when the pass ends or disk gets tight. A forgotten per-loop target dir is
  5+ GB. Check with
  `du -sh /private/var/folders/*/*/T/opencode/* 2>/dev/null | sort -h | tail`.
- If a build dies with `No space left on device`, kill stale `cargo`/`rustc`
  processes and let the watchdog clear the lock before retrying. A retry that
  waits on a dead process's lock can hang for hours.
- Keep runnable binaries in `/tmp` (`/tmp/stratus-control-plane`,
  `/tmp/stratus-operator`, `/tmp/stratus-cli`, `/tmp/stratus-mcp`).
- Prune Docker build cache/images when needed; avoid unnecessary image builds.
- If OrbStack stops under pressure: `orb start`, then restart port-forwards,
  operator, and control plane (recipe in `docs/08-current-state.md`).

Operational gotchas:

- Run the control plane from `apps/control-plane` so views/assets resolve.
- API auth is enabled in the dev cluster; `STRATUS_TOKEN=$(cat
  /tmp/stratus-token)` for CLI/MCP/curl.
- Environment CR names are global slugs; duplicate slugs return `409`.
- Reverb WS is pinned to one pod for presence consistency; event publishes fan
  out to all replicas.
- Before a context compaction, write pending state to `docs/08-current-state.md`.
  On resume, read it before touching the cluster. The 75% rule is in
  **Working in loops → Context budget**.

## Key Documents

- `docs/00-laravel-cloud-teardown.md` — what Laravel Cloud is and how it works.
- `docs/01-open-source-plan.md` — the build plan.
- `docs/02-deploying-to-your-own-cloud.md` — control plane vs data plane, compatibility contract.
- `docs/03-under-the-hood-and-portable-stack.md` — Laravel Cloud's managed vs self-packaged stack, OSS mapping.
- `docs/04-service-by-service-clone.md` — 22-service infrastructure blueprint.
- `docs/05-dogfood-siren.md` — Siren deployment contract and M1 acceptance.
- `docs/06-m0-scaffold.md` — what exists now, what is stubbed, how to verify.
- `docs/07-m1-cluster-validation.md` — per-loop live verification record.
- `docs/08-current-state.md` — authoritative checkpoint, resume checklist,
  restart recipe, gotchas, candidates.
- `docs/09-session-performance.md` — why long sessions slow down, measured
  findings, diagnostics, standing rules, harness improvements.
- `docs/10-feature-gap-inventory.md` — status-verified list of everything
  planned but pending, and the distance to v0.1/v0.3/v1.0.
- `docs/11-github-previews.md` — wiring GitHub/GitLab webhooks, preview
  environment variables, and PR comments.
- `docs/12-first-install.md` — install runbook, local smoke test, browser access.
- `docs/13-agent-quickstart.md` — agent setup, first deploy, safety rules.
- `docs/adr/` — decisions, including ADR-0005 (control plane in Laravel Rust).
