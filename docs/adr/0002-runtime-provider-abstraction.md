# ADR-0002: Runtime provider abstraction (substrate-agnostic)

- Status: Proposed; the default-substrate choice is superseded by ADR-0004 (Kubernetes-first). The `RuntimeProvider` abstraction remains valid and is retained as the seam for future substrates.
- Date: 2026-12-02
- Deciders: project maintainers

## Context

The platform must run on a single VPS on day one (the largest addressable audience) and on Kubernetes for teams that need multi-node scheduling, HA, and isolation. Hard-coding either substrate into the domain model would force a rewrite and leak infrastructure concepts into the product.

Laravel Cloud hides Kubernetes behind an environment abstraction. We need the same: the domain speaks in environments, clusters, releases, and resources, never in Pods, Deployments, or Docker containers.

## Decision

Define a **`RuntimeProvider`** interface in the control plane and implement it per substrate:

- `KubernetesRuntime` (default, v0.1+): operator reconciles CRDs; Deployments, Services, PVCs, NetworkPolicies, HPA/KEDA.
- `DockerRuntime` (future/optional, not v0.1): agent controls Docker/containerd on a host; gateway routes by host.
- `NomadRuntime` (later, if demand).

The interface covers provisioning, deploy, scale, stop/start, exec, logs, metrics, and health. A parallel **`ResourceProvider`** interface covers databases, caches, buckets, and WebSockets.

```
RuntimeProvider
  provision(Environment): void
  deploy(Environment, Release): DeploymentResult
  scale(Environment, replicas): void
  stop(Environment): void
  start(Environment): void
  exec(Environment, command, cluster?): ExecResult
  logs(Environment, LogQuery): LogStream
  metrics(Environment, period): Metrics
  health(Environment): HealthStatus
```

Selection is per target, not per app. An organization can have multiple targets (a VPS, a k3s cluster); an environment is pinned to one target at creation. Placement is explicit; we do not silently migrate workloads between substrates.

## Consequences

Positive:

- One domain model, multiple substrates; no rewrite if a Docker/Nomad adapter is added.
- A substrate-agnostic domain keeps infrastructure concepts out of the product.
- The interface is small enough to test with a `FakeRuntime` conformance suite.

Negative:

- The lowest common denominator constrains the interface; K8s-only features (PDBs, topology spread) need capability flags.
- Each additional substrate duplicates resource semantics (volumes vs PVCs, networks vs NetworkPolicies).
- Scale-to-zero implementations differ per substrate; the SLO must be published per substrate.

Guardrails:

- The domain layer must not import Docker or K8s types.
- Every provider must pass the same conformance suite (deploy, health, rollback, logs, exec, stop/start).
- Capability discovery (`supports('scale_to_zero')`) is explicit; the UI hides unsupported features.
- The API stays substrate-agnostic; `target_id` is the only placement knob.

## Alternatives considered and rejected

- **Docker only:** rejected; caps the product at single-host scale and blocks the platform-team segment.
- **Both from day one:** rejected; one data plane is enough for v0.1. Add other providers only on real demand.
- **No abstraction at all:** rejected; it would leak Kubernetes types into the domain and make a future adapter a rewrite.
