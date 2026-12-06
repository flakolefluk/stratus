# ADR-0001: Build the control plane in Laravel

- Status: Superseded by ADR-0005 (control plane in Laravel Rust). Kept for the decision history.
- Date: 2026-12-02
- Deciders: project maintainers

## Context

We are building an open-source, Laravel-native application platform. The control plane owns organizations, applications, environments, deployments, resources, domains, billing metering, the dashboard, the API, and the CLI backend. It must be approachable to Laravel developers, fast to iterate on, and credible as a dogfooding exercise: the platform should deploy itself.

Alternatives:

1. **Laravel (PHP)** — batteries included, huge contributor pool, first-class queues/scheduler/auth, easy for the target audience to extend.
2. **Go** — best fit for infrastructure, single binary, strong concurrency; slower CRUD velocity, smaller pool of contributors for UI work.
3. **TypeScript (Next.js/NestJS)** — shared language with the CLI/UI, strong ecosystem; two runtimes, more glue.

## Decision

Build the control plane in **Laravel 12+ on PHP 8.4**, using Postgres for state, Valkey for queues/cache, Inertia + React + TypeScript for the dashboard, and a JSON:API layer for the public API.

The data plane (agent, gateway, operator, resource manager) is **Go**. The boundary is a versioned protobuf/gRPC contract.

## Consequences

Positive:

- Dogfooding: the product's core user is the same developer who can read and extend the control plane.
- Fast CRUD, auth, policies, queues, scheduler, notifications, testing (Pest), and Horizon.
- Inertia gives an app-like UI without an SPA/API split; the same models back the UI and API.
- Laravel's ecosystem (Sanctum, Socialite, Fortify, Pennant, Pulse) covers 60% of the platform plumbing.

Negative:

- PHP is not the natural home for long-running infrastructure work; we must keep the data plane in Go.
- Two languages increase the build/test matrix.
- PHP-FPM/Octane performance is adequate for the control plane but not for the gateway; don't blur the line.
- Contributors who dislike PHP may bounce; mitigate with a clean API and a Go data plane.

Guardrails:

- No business logic in controllers; action classes + policies.
- The control plane never touches Docker/containerd directly; only the agent does.
- The control plane must be deployable by Stratus itself by v1.0 (dogfood gate).
- Keep the domain layer framework-light enough to extract if needed.

## Alternatives considered and rejected

- **Go control plane:** rejected for v1 because CRUD/UI velocity and contributor fit matter more than raw performance; the heavy lifting is already in Go.
- **TypeScript control plane:** rejected because it duplicates the CLI language but loses Laravel's auth/queue/scheduler batteries and the dogfooding story.
