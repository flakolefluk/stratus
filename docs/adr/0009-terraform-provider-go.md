# ADR-0009: Terraform provider in Go

> Status: Accepted (v0.1 slice). Date: 2026-12-11.

## Context

Operators asked for a Terraform provider so a Stratus install can be managed
like the rest of their infrastructure. Terraform providers are out-of-process
plugins that speak the HashiCorp plugin protocol. The only supported
implementations are the Go SDKs (`terraform-plugin-framework` and the older
`terraform-plugin-sdk`); there is no Rust SDK for the protocol.

The repository convention is "Laravel Rust everywhere — do not introduce PHP,
Node services, or a second backend language." A provider is not a service: it
is a client that talks to the existing JSON:API over HTTP and holds no state.

## Decision

- The provider lives in `packages/terraform-provider/` as a Go module.
- It depends only on the Terraform plugin SDK and the standard library; all
  control-plane interaction goes through `internal/client` (HTTP + bearer
  token). No business logic is duplicated in Go.
- The provider is versioned and released separately from the control plane.
- Go is used **only** in this package. Control plane, operator, gateway, CLI,
  MCP, and resource manager stay Rust.
- CI builds, vets, formats, and unit-tests the provider; acceptance tests run
  on demand against a live cluster (`TF_ACC=1`), not in CI.

## Consequences

Positive:

- Terraform users can create applications and environments with plan/apply
  and drift detection, using the same API and authorization as the CLI.
- The API stays the single source of truth; the provider is thin.

Negative:

- A second toolchain (Go) is needed to work on that package, and `go.sum`
  becomes another dependency surface to review.
- ~~`scripts/sbom.py` scans `Cargo.lock` only.~~ It also reads `go.sum` since
  loop 604; the provider's Go modules are CycloneDX components.
- The provider must track API changes; it is not generated from OpenAPI like
  the Rust client.

## Scope

v0.1 covers `stratus_application`, `stratus_environment`, `stratus_database`,
`stratus_cache`, `stratus_queue`, and `stratus_bucket`. Environments import
with `<application>/<environment>`; managed resources import with
`<application>/<name>`. Renaming an
application or moving it between organizations replaces it because the API
does not support those operations.
