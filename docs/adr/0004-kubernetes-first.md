# ADR-0004: Kubernetes-first, k3s as the default distribution

- Status: Proposed (supersedes the Docker-first default in ADR-0002)
- Date: 2026-12-02
- Deciders: project maintainers

## Context

The project requirement is "deploy to my own cloud" — anywhere we can run the whole thing, without changing the app. Laravel Cloud itself runs customer workloads on Kubernetes (EKS) with its own operators. The original plan chose Docker-first to lower the install barrier, with a Kubernetes adapter later.

Two things changed the calculus:

1. **The target is Kubernetes.** The user's definition of "my own cloud" is "anywhere we can run the whole thing," and Kubernetes is the portable substrate. A Docker-first platform would be a different product with a different data plane.
2. **Two data planes are expensive.** Maintaining Docker and Kubernetes implementations means two deploy paths, two isolation models, two autoscaling models, two scale-to-zero stories, two test matrices, and two security reviews. For a small team, that is the difference between shipping and not.

k3s removes most of the "Kubernetes is too heavy" objection: a single binary, a single VPS, one command. Managed Kubernetes (EKS/GKE/AKS) covers the high end. The same Helm chart and CRDs work in both.

## Decision

Build **Kubernetes-first**:

- The data plane is a Kubernetes operator + CRDs (`App`, `Environment`, `Release`, `Domain`, `Database`, `Cache`, `Queue`, `Preview`).
- The default distribution is **k3s**, installed with a one-command script.
- The default install is a **batteries-included Helm chart**: control plane, operator, gateway, BuildKit (rootless), Zot registry, CloudNativePG, Valkey, cert-manager, external-dns.
- Stateful dependencies are pluggable: bundled (CloudNativePG, Valkey) or external (Neon/RDS, ElastiCache/external Redis).
- Object storage is **external by default** (S3/R2); SeaweedFS is optional for dev.
- MySQL is **external first**; a bundled Percona/MySQL operator lands in v0.3.
- The control plane can run in-cluster (default) or outside the cluster, managing one or more K8s targets.

The `RuntimeProvider` interface from ADR-0002 is retained as a future seam, but **only `KubernetesRuntime` is implemented** until there is real demand for Docker/Nomad. We do not ship a Docker data plane in v0.1.

Scale-to-zero is implemented with a **gateway wake proxy + Kubernetes scale-to-0**, not CRIU. CRIU checkpoint/restore is a post-1.0 experiment; we publish honest per-runtime wake SLOs (roughly 1–3 s) until then.

## Consequences

Positive:

- One data plane, one operator, one security model, one test matrix.
- True portability: k3s on a VPS, EKS/GKE in a cloud account, on-prem.
- The operator/reconcile model fits the problem (environments, releases, resources).
- Managed resources have mature OSS operators (CloudNativePG, Percona, Valkey).
- Aligns with how Laravel Cloud actually works, so the mental model transfers.

Negative:

- Kubernetes is heavier than `docker compose`; the "one VPS" story depends on k3s and a good installer.
- Running Postgres/MySQL/Valkey in-cluster makes us the operator; backups, upgrades, and HA are our problem.
- Scale-to-zero is slower than Laravel Cloud's CRIU until/unless we invest in checkpoint/restore.
- Some users will ask for a Docker mode; we say no for now.
- Build isolation on K8s still needs gVisor/Kata or a dedicated build node pool.

Guardrails:

- The Helm chart must support external Postgres/MySQL/Valkey/S3/registry from day one.
- No bundled object storage in production; external S3-compatible only.
- PodSecurity `restricted` for tenant namespaces; no privileged pods.
- Build pods run on a dedicated node pool or with gVisor/Kata; never on the control-plane node pool.
- One-command install on k3s must be tested on a 2 vCPU / 4 GB VPS.
- Upgrade path: CRD versioning + Helm hooks; no breaking changes without a migration.

## Alternatives considered and rejected

- **Docker-first (ADR-0002):** rejected as the default. Lower barrier, but a second data plane, weaker portability, and a different product.
- **Both from day one:** rejected for v1. Doubles the surface for a small team.
- **Kubernetes-only with no external adapters:** rejected. Teams already have RDS/ElastiCache/S3/Neon; forcing bundled stateful services would block adoption.
- **Nomad:** rejected for now. Smaller ecosystem, no operator ecosystem for the databases we need, and not what Laravel Cloud uses.

## Supersedes

ADR-0002's default substrate choice ("Docker first, Kubernetes later"). ADR-0002's `RuntimeProvider` abstraction remains valid as a seam; its Kubernetes implementation becomes the only one in v0.1.
