# ADR-0013: Laravel Go is the v0.4 third runtime; development enabled now

- Status: Accepted
- Date: 2026-12-22
- Deciders: project owner

## Context

v0.3 shipped Laravel Rust and Laravel PHP (`ADR-0011`) and released `v0.3.0`
on 2026-12-22. Laravel Go is now available as a beta framework
(`github.com/laravel/go-framework`, module `go.laravel.com`; `laravel/go`
starter; `v0.5.0` tagged 2026-12-22; Go 1.27+, Node 22.18+/24.11+/26). The
owner wants v0.4 to add Laravel Go as the third supported runtime and wants
loop-sized slices ready to start immediately.

Laravel Go fits the existing runtime-spec approach (`ADR-0002`): it builds a
single Go binary, serves `/up`, uses standard environment names
(`APP_KEY`, `DATABASE_URL`, `REDIS_URL`, `QUEUE_CONNECTION`, `CACHE_STORE`,
`REVERB_*`), runs `migrate --force`, `queue:work`, `schedule:run`/`schedule:work`
and `reverb:start`, and ships Inertia/Vite frontends built with Node. The
framework is beta and pre-1.0; support is pinned to tested versions rather
than promising compatibility with every future release.

## Decision

1. **Laravel Go is the v0.4 third runtime**, runtime identifier `laravel-go`,
   spec `packages/runtime-specs/laravel-go.yaml`, implemented through the
   existing runtime abstraction and control plane/operator/gateway/CLI/API/
   MCP surfaces — no control-plane fork.
2. **Development is enabled immediately** starting at `docs/39-laravel-go-runtime-plan.md`
   Phase 0 (runtime spec, runtime value/detection/validation/dispatch, doctor
   dispatch, tests).
3. **v0.1–v0.3 remain Laravel Rust + Laravel PHP**; Laravel Go is v0.4 scope
   and is not added to earlier release contracts.
4. **First implementation scope:** Go 1.27+ single-binary web/queue/scheduler
   deployments with a committed Laravel Go fixture; managed Postgres/Valkey,
   previews, scale-to-zero, Reverb injection, doctor, and release/upgrade
   validation follow in later phases. Shared Reverb presence remains upstream-
   blocked (`ADR-0006` unchanged).
5. **Security and isolation are unchanged:** tenant Go builds/commands run
   only in isolated Jobs (`ADR-0003`); runtime-specific behavior belongs in
   runtime specs, base images, and generated Dockerfiles, not handlers.

## Consequences

- Loops can pick Phase 0 and onward from `docs/39` immediately.
- `docs/31` defines v0.4; `docs/10` and `docs/30` mark Laravel Go planned for
  v0.4; `docs/08` hands off Phase 0 as the next candidate.
- A new `deploy/images/go` base image and `go` release-manifest base-image key
  are added to the Images/Release workflows.
- Other runtimes (Node/Next, Python, Ruby) still wait; the next runtime order
  is settled as Laravel Go.
- Revisit this ADR after the stock Laravel Go fixture passes live on kind;
  update the support matrix, roadmap, and release notes at each milestone.
