# ADR-0008: Images and charts are published to an operator-chosen OCI registry

- Status: Accepted — official publishing to GHCR chosen 2026-12-17
- Date: 2026-12-11 (amended 2026-12-17)
- Deciders: project owner

## Context

Stratus ships four runtime images (control plane, operator, gateway, wake proxy)
and a Helm chart. The project is self-hosted: operators run their own clusters
and often their own registries (GHCR, ECR, Harbor, Zot). The development Mac
cannot reach Docker Hub reliably, and the project has no public registry
credentials today.

Two questions need a stable answer before the first real install:

1. Where do images and the chart live?
2. What does the install path assume about authentication and integrity?

## Decision

- The project publishes its official images from the public repository to
  **GitHub Container Registry** under `ghcr.io/flakolefluk/stratus/*` through
  the `Images` workflow on pushes to `main`: the four runtime images
  (`control-plane`, `operator`, `gateway`, `wake-proxy`) tagged with the chart
  version, `main`, and `sha-<short>`, plus the base images
  `rust:1.100-bookworm` and `php:{8.5,8.6}-{fpm,octane}-bookworm`.
- The chart still takes repository/tag/digest values for every image so
  operators can mirror or override to their own registry (ECR, Harbor, Zot,
  or a private mirror).
- The chart is **packaged and published as an OCI artifact** with
  `make chart-publish` (default `ghcr.io/flakolefluk/stratus/charts`), and can
  be signed with `make chart-sign` (cosign). Helm installs it with
  `helm upgrade --install ... oci://<registry>/stratus`.
- **CI generates a CycloneDX SBOM** for every image build and uploads it as an
  artifact. Signing/attestation remains optional until an operator supplies a
  keyless identity or signing key.
- **No registry credentials live in the chart.** Private pulls use Kubernetes
  image pull secrets, set through the environment registry API or the default
  ServiceAccount before install.
- Chart defaults point at `ghcr.io/flakolefluk/stratus/*` (the project's
  public GHCR namespace); a real install may override them for a mirror.

## Consequences

- The install runbook can pull official images from GHCR without a local build
  or push for a standard install.
- Operators can mirror images and charts into an air-gapped registry.
- Reproducibility is by tag for development; pin the published manifest digests
  in the chart (`*.digest`) for immutable releases.
- Public publishing to GHCR is decided; the repository is public and GitHub
  Actions provides the OIDC identity needed for keyless signing.
- Keyless cosign signing needs an OIDC identity (CI) or a managed key; local
  key signing is verified and documented. Enabling keyless signing in the
  Images workflow remains a follow-up.

## Alternatives considered

- **Bundle images in the chart.** Rejected: Helm is not an image transport and
  it bypasses registry scanning/retention.
- **Pin GHCR as the only registry.** Rejected: official images publish to GHCR
  as the default, but self-hosted operators still need mirrors and private
  registries.
- **Depend on Docker Hub for base images at install time.** Rejected: runtime
  nodes should pull only from the operator's registry; base images are a build
  concern.
