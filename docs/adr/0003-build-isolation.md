# ADR-0003: Treat builds as untrusted and isolate them

- Status: Accepted (partial)
- Date: 2026-12-02
- Deciders: project maintainers

## Context

A build runs arbitrary code from a customer repository: `composer install` scripts, npm postinstall, Makefiles, and arbitrary user-defined build commands. On a self-hosted platform, the build host is also the host that runs the control plane and other tenants' workloads. A container escape or a malicious build script can compromise every tenant.

Coolify-style tools commonly run builds with access to the Docker socket, which is effectively root on the host. We cannot ship that as the default.

Threats:

- Build script reads the host filesystem or Docker socket.
- Build script reaches cloud metadata (`169.254.169.254`) and steals credentials.
- Build script mines crypto or launches network attacks.
- Malicious dependency exfiltrates build secrets.
- Image contains malware or a critical CVE.
- Noisy build starves other tenants (CPU, memory, disk, pids).

## Decision

**Builds are untrusted by default and run in a disposable, resource-limited sandbox with no host mounts and no container runtime socket.**

Implementation tiers:

1. **Baseline (v0.1, Docker):**
   - Rootless BuildKit in a dedicated container, separate from the agent and control plane.
   - No `/var/run/docker.sock`; no host bind mounts; ephemeral workspace.
   - cgroup limits: CPU, memory, pids, disk; wall-clock timeout (15 min default).
   - Network: egress through a proxy with an allowlist (package registries, git hosts); block RFC1918, link-local, and metadata endpoints.
   - Secrets via BuildKit secret mounts; never `ARG`/`ENV`; scrub logs.
   - Build cache isolated per application.
2. **Hardened (v0.3, optional):** gVisor (`runsc`) or Kata Containers runtime class for the build.
3. **Paranoid (post-1.0):** Firecracker microVM per build with snapshot/restore for cache.

Supply chain:

- Base images pinned by digest, rebuilt weekly.
- SBOM (syft) + vulnerability scan (Trivy) on every image; policy to block critical CVEs (configurable).
- Images signed with cosign; admission verifies signatures in K8s mode.
- Reproducible builds: generated Dockerfile is committed to the release record for audit.

Runtime workloads get the same treatment at a lower intensity:

- Rootless containers, seccomp, no-new-privileges, read-only rootfs where possible.
- Per-environment network; no cross-tenant traffic.
- CPU/memory/pids/disk quotas; OOM isolation.
- No privileged containers; no host PID/net namespaces.

## Implementation status (loops 590-760)

- Rootless BuildKit in a per-deployment Job with an ephemeral workspace, a
  wall-clock timeout, a shared cache, and no Docker socket.
- `STRATUS_BUILD_RUNTIME_CLASS` puts build Jobs on an existing sandbox
  RuntimeClass; `STRATUS_TENANT_RUNTIME_CLASS` does the same for application
  Deployments, canaries, queues, schedulers, Reverb, and one-off command Jobs.
  The chart exposes them as `isolation.buildRuntimeClass` and
  `isolation.tenantRuntimeClass`; installing gVisor/Kata and its RuntimeClass
  remains a cluster/deployment decision.
- Tier 2 is exercised in the dev kind node: gVisor `runsc` +
  `RuntimeClass/gvisor` run tenant Deployments, one-off command Jobs, and the
  privileged rootless BuildKit build Job (`/proc/version` `4.19.0-gvisor`;
  image built and pushed in loop 597).
- Build and command pods carry no service-account token and run with explicit
  CPU, memory, and ephemeral-storage requests/limits (loop 598); the memory
  and disk limits are enforced by the kubelet (OOM kill, eviction).
- Opt-in egress policies (`isolation.egress.blockMetadata`) apply DNS plus
  "everything except link-local" per environment and per Job component, and
  are removed when disabled (loop 600). They need a CNI that enforces
  NetworkPolicy; denial has not been proven on kindnet.
- Egress policy denial was proven on Calico (loop 618; kindnet does not
  enforce NetworkPolicy), and admission-time image verification ships as an
  opt-in `ValidatingAdmissionPolicy` (`isolation.imagePolicy`, loop 758).
- Per-process (pids) limits are a kubelet setting, not a pod field:
  `make preflight` reads each node's `podPidsLimit` and the k3s runbook
  installs with `--kubelet-arg pod-max-pids=512` (loop 760). A real cloud
  metadata endpoint remains unavailable locally.
- Still pending from this ADR: build-secret isolation beyond the git token,
  and installing a sandbox RuntimeClass on a real production cluster.

## Consequences

Positive:

- The default install is safe enough for a shared VPS with multiple tenants.
- A compromised build does not imply a compromised host.
- Clear upgrade path to stronger isolation without changing the product model.

Negative:

- Builds that need Docker-in-Docker, host networking, or privileged access won't work; document the limitation and offer a "dedicated builder" escape hatch.
- Egress allowlists can break obscure package sources; provide an org-level override with a warning.
- gVisor/Kata add operational complexity and reduce syscall compatibility.
- Scanning/signing adds build time; make it asynchronous where possible.

Guardrails:

- The agent never exposes the Docker socket to tenants.
- The build container cannot resolve the control-plane database or the agent's credentials.
- Any escape hatch (privileged build, host network) is opt-in per organization, audited, and visually marked as unsafe.
- A CI test suite attempts known escapes (socket mount, metadata access, host path, fork bomb) and must fail closed.

## Alternatives considered and rejected

- **Run builds on the control plane host with Docker:** rejected; unacceptable blast radius.
- **Require users to provide pre-built images only:** rejected; kills the core DX.
- **Delegate all builds to external CI:** rejected; the platform must own the deploy loop and support deploy hooks for teams that prefer CI.
- **Kubernetes-only builds:** rejected; Docker is the default substrate.
