# ADR-0005: Build the control plane and platform services in Laravel Rust

- Status: Accepted (supersedes ADR-0001)
- Date: 2026-12-02
- Deciders: project owner

## Context

The project owner prefers Laravel Rust for everything and already ships a Laravel Rust application (Siren). The original ADR-0001 chose Laravel PHP for the control plane to maximize contributor familiarity and CRUD velocity. That choice would split the stack, duplicate the dogfooding story, and force the team to maintain two application toolchains while the platform's first tenant is a Rust app.

Siren proves the framework can carry a real application: 31 tests, Postgres + pgvector, Redis queues, durable workflows, Reverb, policies, sessions, bearer tokens, Inertia, and a 62 MB release binary. It also surfaces the beta constraints (pin `0.1.4`, upgrade contract tests, no SMTP, Reverb production is local-only).

Constraints:

- v0.1 supports **Laravel Rust applications only**.
- Siren is the first tenant and the M1 acceptance target.
- The platform is Apache-2.0 and must be approachable to Laravel developers, including the Laravel Rust community.
- The control plane is orchestration-heavy (state machines, queues, workflows, webhooks, RBAC), not data-plane throughput-heavy.

## Decision

Build the **control plane as a Laravel Rust application**:

- Axum/Tokio under the framework, Laravel conventions in the app.
- Inertia v3 + React + TypeScript + Tailwind for the dashboard.
- Postgres for state, Valkey for queues/cache, S3-compatible object storage.
- Laravel Rust queues, workflows, scheduling, mail/notifications, policies, and validation.
- The same `laravel` CLI workflow (`laravel migrate`, `laravel route:list`, `laravel dev`).

Build the **other services in Rust too**, using the right crate for the job:

- `services/operator` — `kube-rs` Kubernetes operator.
- `services/gateway` — `axum`/`hyper` edge proxy with wake, cache, and rate limiting.
- `services/resource-manager` — Rust DB/cache lifecycle and backup jobs.
- `apps/cli` — Rust CLI (`clap`).
- `apps/mcp` — Rust MCP server.

**v0.1 runtime support is Laravel Rust only.** PHP, Node, Python, Ruby, and Go runtimes are post-v0.1. The runtime abstraction remains, but only `laravel-rust` is implemented first.

## Consequences

Positive:

- One language and one toolchain across control plane, CLI, MCP, and data-plane services.
- Strong dogfooding: the platform is built with the same framework it deploys.
- The first tenant (Siren) and the platform share conventions, skills, and debugging tools.
- Rust runtime economics and correctness for the control plane.
- A credible answer to "can Laravel Rust carry a real product?" — the platform itself is the proof.

Negative:

- Laravel Rust is beta (`0.1.x`); API churn is a real risk. Mitigate by pinning, keeping an upgrade contract suite, and isolating framework calls behind domain modules.
- Smaller contributor pool than Laravel PHP; the skills in `.agents/skills/` and the installed docs reduce the ramp.
- Some framework gaps (e.g., no SMTP; production Reverb is not bundled) require platform-level adapters or documented workarounds.
- Fewer off-the-shelf admin/UI packages; the dashboard is bespoke Inertia + React.
- Hiring/contracting is narrower; acceptable for a small team.

Guardrails:

- Pin `laravel-rust` to an exact minor/patch in `Cargo.toml`; upgrade deliberately with the contract suite.
- Keep the HTTP/API contract independent of framework internals; a future fallback to plain Axum must be possible without changing clients.
- Run `cargo fmt --check`, `cargo clippy --all-targets`, and `cargo test` in CI.
- Every framework upgrade runs the Siren E2E scenario plus the platform contract tests.
- Do not introduce PHP, Node services, or a second backend language. Frontend tooling (Vite/React) is the only JavaScript.

## Alternatives considered and rejected

- **Laravel PHP control plane (ADR-0001):** rejected by the owner's preference and to avoid a two-language stack. The plan and data model remain valid; only the implementation language changes.
- **Go control plane:** rejected; loses the Laravel Rust dogfooding story and the shared skills/conventions with Siren.
- **TypeScript control plane:** rejected; adds a third runtime and loses the batteries (queues, workflows, policies) that Laravel Rust already provides.
- **Rust control plane without Laravel Rust (plain Axum):** rejected for v0.1; we would rebuild auth, queues, workflows, validation, and Inertia integration. Keep plain Axum as the fallback if the framework blocks a critical path.

## Supersedes

ADR-0001 (control plane in Laravel). ADR-0002 (runtime abstraction), ADR-0003 (build isolation), and ADR-0004 (Kubernetes-first) remain in force.
