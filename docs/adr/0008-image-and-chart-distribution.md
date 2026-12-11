# ADR-0008: Images and charts are published to an operator-chosen OCI registry

- Status: Accepted
- Date: 2026-12-11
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

- Images are **built by the release pipeline and pushed to a registry the
  operator chooses**. The chart takes repository/tag values for every image;
  it does not assume GHCR, Docker Hub, or a bundled registry.
- The chart is **packaged and published as an OCI artifact** with
  `make chart-publish`, and can be signed with `make chart-sign` (cosign).
  Helm installs it with `helm upgrade --install ... oci://<registry>/stratus`.
- **CI generates a CycloneDX SBOM** for every image build and uploads it as an
  artifact. Signing/attestation remains optional until an operator supplies a
  keyless identity or signing key.
- **No registry credentials live in the chart.** Private pulls use Kubernetes
  image pull secrets, set through the environment registry API or the default
  ServiceAccount before install.
- Defaults point at `ghcr.io/stratus/*` only as placeholders; a real install
  overrides them.

## Consequences

- The install runbook must build or push images before `helm install`; it does.
- Operators can mirror images and charts into an air-gapped registry.
- Reproducibility is by tag today; pinning by digest is a follow-up.
- Public publishing to GHCR/Docker Hub remains a hosting/credentials decision,
  not a code one.
- Keyless cosign signing needs an OIDC identity (CI) or a managed key; local
  key signing is verified and documented.

## Alternatives considered

- **Bundle images in the chart.** Rejected: Helm is not an image transport and
  it bypasses registry scanning/retention.
- **Pin GHCR as the only registry.** Rejected: self-hosted operators need
  mirrors and private registries.
- **Depend on Docker Hub for base images at install time.** Rejected: runtime
  nodes should pull only from the operator's registry; base images are a build
  concern.
