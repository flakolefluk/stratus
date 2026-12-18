# ADR-0012: Tenant app images use bundled Zot by default with external registries supported

- Status: Accepted
- Date: 2026-12-18
- Deciders: project owner

## Context

Stratus's own platform images (`control-plane`, `operator`, `gateway`,
`wake-proxy`, Rust/PHP base images) are published to GHCR by the `Images` and
`Release` workflows. Tenant applications deployed from Git need a separate
registry for the images BuildKit builds from their repositories:

1. BuildKit pushes the built app image to a registry.
2. Kubernetes kubelets pull that image to run the app pods.

That app image must remain pullable later for restarts, rollbacks,
scale-to-zero wake, and scheduling onto new nodes. The repository already
has both chart modes:

- bundled Zot: `registry.enabled=true` (default), a single-replica Deployment
  with a RWO PVC, cluster-local service
- external registry: `registry.enabled=false` + `registry.url`
- bundled rootless BuildKit: `buildkit.enabled=true` (default)
- external BuildKit: `buildkit.enabled=false` + `buildkit.addr`

The open question was which mode is the supported default and whether both
are first-class.

## Decision

- **Bundled Zot + bundled rootless BuildKit is the default for single-host /
  quickstart installs.** A fresh k3s install gets Git builds working without an
  external registry account. This is the path for the first real-host
  acceptance (e.g., a single Oracle/VPS host).
- **Bundled Zot is explicitly single-cluster/single-node and non-HA.** It is
  not a substitute for a shared/HA registry. Its PVC, retention/prune, and
  recovery story (rebuild from Git if the PVC is lost) are documented.
- **External registries are a first-class, configurable mode.** Operators set
  `registry.enabled=false` and `registry.url` (ECR, Harbor, GHCR, OCIR, a
  central self-hosted Zot/Harbor, etc.) and supply TLS/credentials plus image
  pull secrets. `registry.enabled=false` disables the bundled Zot template;
  `buildkit.enabled=false` + `buildkit.addr` selects an external BuildKit when
  desired. Multi-node/HA and multi-cluster installations use this mode.
- The one-command k3s installer exposes both modes (bundled default, external
  overrides) and the runbook documents both, including the limitation and
  migration note: switching registries requires rebuilding/redeploying
  existing images; v0.1 does not copy images between registries.
- **Do not conflate the two image planes:** platform images come from GHCR
  (published by this repo), tenant app images live in the selected
  application registry (bundled Zot or external).
- **Support both.** Bundled is the default; external is not a second-class
  hack and must have working credentials, pull-secret, and install-path
  wiring, not just a URL value.

## Consequences

- Bundled Zot stays in the chart and local/dev tooling (the dev host Zot on
  `127.0.0.1:5050` is developer infrastructure and is independent of the
  production default).
- External mode needs follow-up hardening before it is complete: registry
  push credentials for in-cluster BuildKit Jobs, automatic pull-secret
  attachment for built environment images, custom CA/insecure settings,
  k3s installer env flags, live validation against a private/external
  registry, and tests for the chart/installer wiring.
- Image retention/prune (`STRATUS_REGISTRY_RETENTION`,
  `maintenance:prune-registry`) applies to the configured registry; bundled
  Zot backups/rebuild-from-Git guidance belongs in the install runbook.
- Cross-cluster/HA users must bring a central external registry; bundled Zot
  should not be presented as multi-cluster-capable.
