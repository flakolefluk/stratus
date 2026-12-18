# Decision log

> Index of the ADRs in `docs/adr/`. Update the ADR (or supersede it) rather
> than contradicting it silently; a decision is a commitment, not a snapshot.

| ADR | Decision | Status |
| --- | --- | --- |
| 0001 | Control plane in Laravel (the original framework choice) | Superseded by 0005 |
| 0002 | Runtime provider abstraction: specs define build/deploy behavior | Accepted |
| 0003 | Build isolation: tenant code runs only in isolated pods/VMs | Accepted |
| 0004 | Kubernetes first (CRDs + operator as the data plane) | Accepted |
| 0005 | Control plane in Laravel Rust | Accepted |
| 0006 | Managed Reverb topology (one pod, pinned presence, fan-out) | Accepted |
| 0008 | Image and chart distribution (local harness first, registry later) | Accepted — publishes to `ghcr.io/flakolefluk/stratus/*` |
| 0009 | Terraform provider in Go (plugin protocol) | Accepted |
| 0010 | Agent-first interface and security model | Accepted, shipped through loop 729 |
| 0011 | Laravel PHP is the v0.3 second runtime; development enabled ahead of real-host install | Accepted |

## How decisions map to code

- 0002: `packages/runtime-specs/`, build plan/Job code.
- 0003: deploy Jobs, operator pod specs, CI container builds.
- 0004/0005: `deploy/helm/`, CRDs, `services/operator/`, control plane.
- 0006: `services/operator` Reverb reconcile + control-plane broadcast.
- 0008: `deploy/images/`, `make install-local`, chart publish scripts.
- 0009: `packages/terraform-provider/`.
- 0010: `services/tokens`, `effects`, `approvals`, `api_usage`, MCP, docs 13/14/21/25.

## Open decisions

- ~~Registry for published multi-arch images (ghcr vs self-hosted Zot).~~
  Decided: repository is public; official images and base images publish to
  GHCR under `ghcr.io/flakolefluk/stratus/*` via the `Images` workflow (loop
  826, ADR-0008). Operators can still override to a mirror.
- Keyless cosign identity (OIDC issuer) — GitHub Actions OIDC is now available;
  enabling keyless signing in the Images workflow is next.
- HA topology and Postgres HA operator choice.
- DNS-01 provider and credential model.
- Billing/invoice scope for v1.0 (usage attribution exists today).
- ~~Second runtime order (PHP/Laravel vs Node).~~ Decided: Laravel PHP first
  (ADR-0011; development enabled 2026-12-16, `docs/37`).

## Rules

1. Irreversible or cross-cutting changes need an ADR before code.
2. An ADR records context, decision, consequences, and alternatives.
3. Superseding an ADR updates the old one's status and links the new one.
4. Implementation status belongs in the ADR appendix and `docs/08`.
5. Security decisions (isolation, agent authority, secrets) are reviewed
   against ADR-0003 and ADR-0010.
